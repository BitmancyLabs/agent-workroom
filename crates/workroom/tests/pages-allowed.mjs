// seconds: 10
// An "always allow" given for one task, taken back from the task's details: it is listed there in the words it was
// offered in, one press takes it back, and the next such request asks again. A task with none shows no such card. The
// same at every window size.
//   node pages-allowed.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-allowed");
const { b, ok, get, post } = w;
const CARD = "#d-allowed";
const asks = (id, command) => waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.find((p) => p.input.command === command), `${command} to be asked about`, 30000);

try {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Allowed here", prompt: "bash touch one.txt\nbash mkdir two", mode: "ask" });
  await post(`/api/tasks/${id}/start`);
  await asks(id, "touch one.txt");
  await b.viewport(1280, 900, false);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#asks .perm-more", 30000);
  ok(await b.evaluate(`!document.querySelector('${CARD}')`), "a task with nothing always allowed shows no list of it");
  await b.click("#asks .perm-more"); await b.click("#asks .perm-always");
  await b.wait(`${CARD} [data-rule]`, 10000);
  ok(/Always allowed in this task/.test(await b.text(CARD)) && /Run commands that start with “touch”/.test(await b.text(`${CARD} [data-rule]`)), "what was allowed for the task is listed in its details, in words", await b.text(CARD));
  await asks(id, "mkdir two");
  await b.until("/mkdir two/.test(document.querySelector('#asks')?.innerText ?? '')", "the second request on the page");
  await b.click("#asks .perm-allow");
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return !v.permissions.length && v.turns.at(-1)?.state === "done"; }, "the turn to end", 30000);

  // At each size the card and its button are whole in the panel; under 760 px the details open over the conversation.
  for (const [width, height, phone] of [[1280, 900], [950, 865], [710, 860], [390, 844, true]]) {
    await b.viewport(width, height, !!phone); await b.reload(); await b.wait("#t-panel", 10000); await b.settle();
    if (!(await b.evaluate(`document.querySelector('${CARD}')?.checkVisibility() ?? false`))) await b.click("#t-panel");
    await b.until(`document.querySelector('${CARD}')?.checkVisibility()`, `the list at ${width}`, 5000);
    const fits = await b.evaluate(`(() => { const c = document.querySelector('${CARD}').getBoundingClientRect(), e = document.querySelector('${CARD} button').getBoundingClientRect(); return e.width > 60 && e.left >= c.left && e.right <= c.right && c.right <= innerWidth && c.width > 200; })()`);
    ok(fits, `${width} wide: the list and its Take back are whole in the details`);
    await b.evaluate(`document.querySelector("${CARD}").scrollIntoView({ block: "center" })`);
    if (width === 950) await w.shot("allowed-950.png");
    if (phone) await w.shot("allowed-phone.png");
  }

  await b.click(`${CARD} button`);
  await b.gone(CARD, 10000);
  ok(!(await get(`/api/tasks/${id}`)).task_rules.length, "Take back takes it out, and the list goes with its last one");
  const said = await get(`/api/record?task=${id}&limit=20`);
  ok(/task\.rule_removed/.test(JSON.stringify(said)), "taking it back is in the record");
  await post(`/api/tasks/${id}/prompt`, { text: "bash touch three.txt" });
  ok(!!(await asks(id, "touch three.txt")), "the next such command asks again");
} catch (e) { await w.done(e); }
await w.done();
