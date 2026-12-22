// Tasks that wait in line for room, as a person sees and works them: a Start with no room says the task's place and what
// it waits for, on the task, in the list, on the board and on its card there; one is let go first, one is started now
// anyway, and one is taken out of the line.
//   node pages-turn-line.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-turn-line");
const { b, ok, get, post } = w;
const pid = w.project.id;
const LINE = "[data-place-in-line]";
const line = async (id) => (await get(`/api/tasks/${id}`)).task.line;
const make = async (title, prompt) => (await post("/api/tasks", { project_id: pid, title, prompt })).id;
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };
const lineSays = (words) => b.until(`document.querySelector('${LINE}')?.innerText.includes(${JSON.stringify(words)})`, `the line to say ${words}`, 15000);

try {
  fs.writeFileSync(`${w.base}/settings.toml`, '[machine]\nturns = "1"\n');
  const busy = await make("Takes the only place", "sleep 100");
  await post(`/api/tasks/${busy}/start`);
  const [one, two] = [await make("Write the letter", "say one"), await make("Sort the photos", "say two")];

  // Start, with no room: the page says where it stands, and offers Start no more.
  await openTask(one);
  await b.click("#act-start");
  await b.wait(LINE, 20000);
  await lineSays("Waiting for room: it is next");
  ok(/this machine runs 1 turn at once/.test(await b.text(LINE)) && await b.evaluate("document.querySelector('#act-start').hidden")
    && /Waiting for room/.test(await b.text("#t-state")), "a task started with no room says its place and what it waits for", await b.text(LINE));
  ok(!(await b.evaluate(`!!document.querySelector('${LINE} [data-line=first]')`)), "the next in line is offered no Let it go first");
  await openTask(two);
  await b.click("#act-start");
  await lineSays("Waiting for room: 1 ahead of it");
  await w.shot("turn-line-task.png");

  // The list and the board say it too.
  await w.open("tasks");
  await b.until(`/1 ahead of it/.test(document.querySelector('#task-table tr[data-task="${two}"] .t-state')?.innerText ?? '')`, "the list to say its place");
  ok(/it is next/.test(await b.text(`#task-table tr[data-task="${one}"] .t-state`)), "the list says each one's place");
  await w.open("board");
  await b.wait(`[data-card="${two}"] [data-in-line]`, 20000);
  ok(/1 ahead of it · this machine runs 1 turn at once/.test(await b.text(`[data-card="${two}"] [data-in-line]`)), "its card on the board says its place and what it waits for",
    await b.text(`[data-card="${two}"]`));
  await w.shot("turn-line-board.png");

  // From its card: let it go first. The other's page follows.
  await b.click(`[data-card="${two}"] a[href="#task-${two}"]`);
  await b.wait(`#card-panel ${LINE} [data-line=first]`, 20000);
  await b.click(`#card-panel ${LINE} [data-line=first]`);
  await waitFor(async () => (await line(two)).ahead === 0 && (await line(one)).ahead === 1, "it to be first", 10000);
  await b.until(`/it is next/.test(document.querySelector('#card-panel ${LINE}')?.innerText ?? '')`, "the card to say it is next");
  ok(true, "one is let go first from its card");
  await openTask(one);
  await lineSays("Waiting for room: 1 ahead of it");

  // While it is open, the one ahead of it is started anyway: its own place moves up by itself.
  await post(`/api/tasks/${two}/line/now`);
  await lineSays("Waiting for room: it is next");
  ok(true, "an open task's place follows the line");

  // Taken out: it can be started again. Then started now, beside the one that runs.
  await b.click(`${LINE} [data-line=out]`);
  await b.gone(LINE, 10000);
  await b.until("!document.querySelector('#act-start').hidden", "Start to be offered again");
  ok((await line(one)) === null && /You took it out of the line/.test(await b.text("#stream")), "one is taken out of the line, and can be started again");
  await b.click("#act-start");
  await b.wait(`${LINE} [data-line=now]`, 20000);
  await b.click(`${LINE} [data-line=now]`);
  await waitFor(async () => { const v = await get(`/api/tasks/${one}`); return v.task.state === "idle" && v.turns.length === 1; }, "it to have run", 30000);
  ok((await get(`/api/tasks/${busy}`)).task.state === "working", "one is started now anyway, while the place is taken");
  await b.gone(LINE, 10000);
  await w.done();
} catch (e) { await w.done(e); }
