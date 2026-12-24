// seconds: 12
// fits: crates/workroom/web-app/src/lib/api.ts crates/workroom/web-app/src/lib/toast.ts crates/workroom/web-app/src/shell/toast.tsx
// A press whose answer takes long says so after a few seconds, for as long as it takes, so nobody takes it for lost: then
// the answer's own words. One that is answered soon says only those.
//   node pages-still.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-still");
const { b, ok, post } = w;
const note = `(document.querySelector("#toast").hidden ? "" : document.querySelector("#toast-text")?.textContent ?? "")`;

try {
  const discard = async (id) => {
    await b.goto(`${w.url}#task-${id}`);
    await b.until("document.querySelector('#act-discard') && !document.querySelector('#act-discard').hidden", "Discard to be offered", 10000);
    await b.click("#act-discard");
    await b.until("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].some((e) => /^Discard/.test(e.innerText.trim()))", "the question");
    await b.evaluate("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].find((e) => /^Discard/.test(e.innerText.trim())).click()");
  };
  const make = async (title) => (await post("/api/tasks", { project_id: w.project.id, title, prompt: "writenow a.txt a" })).id;
  const slow = await make("Slow"), quick = await make("Quick");
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${slow}/discard`, requestStage: "Request" }] });
  const held = b.next("Fetch.requestPaused");
  await discard(slow);
  const { requestId } = await held;
  await sleep(1000);
  ok(await b.evaluate(note) === "", "a press that is not answered yet says nothing in the first second");
  await b.until(`/^Still working on it\\./.test(${note})`, "the note that it goes on", 8000);
  await w.shot("still.png");
  await sleep(5500);
  ok(/^Still working on it\. You need not press it again\.$/.test(await b.evaluate(note)), "the note stays for as long as the answer is out, longer than other notes", await b.evaluate(note));
  await b.send("Fetch.continueRequest", { requestId });
  await b.until(`/discarded/i.test(${note})`, "the answer's own words in its place", 10000);
  await b.send("Fetch.disable");
  ok(true, "the answer's own words come in its place");
  await b.evaluate("window.__notes = []; new MutationObserver(() => window.__notes.push(document.querySelector('#toast-text')?.textContent)).observe(document.querySelector('#toast'), { subtree: true, childList: true, characterData: true, attributes: true })");
  await discard(quick);
  const pressed = Date.now();
  await b.until(`/discarded/i.test(${note})`, "the note of the quick one", 10000);
  const took = Date.now() - pressed;
  await sleep(4000);
  ok(took > 2500 || !(await b.evaluate("window.__notes.join('|')")).includes("Still working"), "one that is answered soon never says it", await b.evaluate("window.__notes.join('|')"));
  await w.done();
} catch (e) { await w.done(e); }
