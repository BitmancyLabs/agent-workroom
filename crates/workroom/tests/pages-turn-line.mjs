// seconds: 25
// Tasks that wait in line for room, as a person sees and works them: a Start with no room says the task's place and what
// it waits for, on the task, in the list, on the board and on its card there; one is let go first, one is started now
// anyway, and one is taken out of the line.
//   node pages-turn-line.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-turn-line", { env: (base) => ({ WORKROOM_TEST_MEMINFO_FILE: `${base}/meminfo` }) });
const { b, ok, get, post } = w;
const GB = 1024 * 1024; // in the kB of /proc/meminfo
const free = (gb) => fs.writeFileSync(`${w.base}/meminfo`, `MemTotal: ${64 * GB} kB\nMemAvailable: ${gb * GB} kB\n`);
free(32);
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

  // Too little memory beside one that runs: the task says what the computer reports, and opens the setting.
  fs.writeFileSync(`${w.base}/settings.toml`, '[machine]\nfree_memory = "8"\n');
  free(5);
  const [holds, waits] = [await make("Holds the memory", "sleep 100"), await make("Needs more memory", "say three")];
  await post(`/api/tasks/${holds}/start`);
  if (await line(holds)) await post(`/api/tasks/${holds}/line/now`);
  await waitFor(async () => (await get(`/api/tasks/${holds}`)).task.state === "working", "one to run", 30000);
  await openTask(waits);
  await b.click("#act-start");
  await b.wait(LINE, 20000);
  await lineSays("8 GB of memory must be free for one more: this computer reports 5.0 GB as free");
  await w.shot("turn-line-memory.png");
  await b.click(`${LINE} [data-line=setting]`);
  await b.until(`(() => { const r = document.querySelector('#settings-body .setting[data-key="machine.free_memory"]'); return !!r?.offsetParent && r.contains(document.activeElement); })()`,
    "the setting to be shown, with the focus in it", 15000);
  ok(/Memory that must stay free/.test(await b.text('#settings-body .setting[data-key="machine.free_memory"]')), "a task that waits for memory opens the setting it waits for");
  await b.click("#settings-close");
  await post(`/api/tasks/${waits}/line/out`);
  for (const t of [holds, busy]) if ((await get(`/api/tasks/${t}`)).task.state === "working") await post(`/api/tasks/${t}/stop`);
  free(32);

  // Heavy commands wait for each other in the same words: one place, taken by one task's check, and another's waits.
  fs.writeFileSync(`${w.base}/settings.toml`, '[machine]\ncommands = "1"\n');
  await post(`/api/projects/${pid}/check-command`, { command: w.GATE });
  const [first, next] = [await make("Checks the figures", "writenow a.txt a"), await make("Checks the letter", 'writenow b.txt b\nwrs [["run_check", {"command": "test -e b.txt"}]]\nsleep 6')];
  await post(`/api/tasks/${first}/start`);
  await waitFor(async () => (await get(`/api/tasks/${first}`)).check?.state === "running", "the first check to run", 30000);
  await post(`/api/tasks/${next}/start`);
  await openTask(next);
  await lineSays("The agent's check waits for room: it is next");
  ok(/The agent asked for a check: it waits for room on this machine/.test(await b.text("#stream")), "an agent's own check that waits says so in the conversation", await b.text("#stream"));
  await lineSays("The project's check waits for room: it is next");
  await b.until("!!document.querySelector('#t-check .pill')", "the check's pill", 10000);
  ok(/this machine runs 1 heavy command at once\. It starts by itself/.test(await b.text(LINE)) && /check waits for room/.test(await b.text("#t-check"))
    && !(await b.evaluate(`!!document.querySelector('${LINE} button')`)), "a task whose check waits says so, and what for", `${await b.text(LINE)} | ${await b.text("#t-check")}`);
  await w.shot("heavy-command-waits.png");
  await w.openGate(first);
  await b.gone(LINE, 30000);
  await b.until("/check running/.test(document.querySelector('#t-check')?.innerText ?? '')", "the check to start by itself", 10000);
  ok(true, "it starts by itself when the other is done");
  // Asked for elsewhere (another tab), the wait is no event of the task's own: its open page hears that the line moved.
  await openTask(first);
  await post(`/api/tasks/${first}/check`);
  await lineSays("The project's check waits for room: it is next");
  ok(/check waits for room/.test(await b.text("#t-check")), "an open task's page follows the line of heavy commands by itself", await b.text("#t-check"));
  await w.done();
} catch (e) { await w.done(e); }
