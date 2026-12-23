// seconds: 10
// A project's quick check, as a person sets it up and sees it: written in the project's settings with no other check;
// what it prints shows in the task's conversation while it still runs; and its end is said as what it is, never as the
// project's check: no "passed", nothing in the task's head.
//   node pages-quick-check.mjs WORKROOM [PICTURE-FOLDER]
import { mkdirSync, writeFileSync } from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-quick-check");
const { b, ok, get, post } = w;
const pid = w.project.id;
// It says its first line, then waits until the page has shown it (the file `go` in its own kept folder).
const LOOK = `echo "looking at the letters"; i=0; while [ ! -e "$WORKROOM_KEPT_DIR/go" ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done; ! xargs -0 grep -Hn guarantee -- < "$WORKROOM_CHANGED_FILES"`;
const quick = `[...document.querySelectorAll("#stream .event.quick")]`;

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-quick", 10000);
  ok(/with or without a check above/.test(await b.text("#ps-check")) && /It never counts as the check/.test(await b.text("#ps-check")),
    "the settings say what a quick check is for and that it never counts as the check", await b.text("#ps-check"));
  await b.type("#ps-check-quick", LOOK);
  await b.click("#ps-check-save");
  await waitFor(async () => { const p = (await get("/api/state")).projects.find((x) => x.id === pid); return p?.quick_check === LOOK && !p?.check_command; }, "the quick check to be saved", 10000);
  ok(true, "a quick check is saved with no other check");
  await w.shot("quick-check-settings.png");
  // Changed elsewhere (another window, a terminal) while the settings are open, the box shows the new one.
  await post(`/api/projects/${pid}/check-command`, { command: "", quick: "true" });
  await b.until("document.querySelector('#ps-check-quick').value === 'true'", "the box to follow a change made elsewhere", 10000);
  ok(await b.evaluate("document.querySelector('#ps-check-save').disabled"), "a quick check changed elsewhere shows in the open settings, and nothing is left to save");
  await post(`/api/projects/${pid}/check-command`, { command: "", quick: LOOK });

  const id = (await post("/api/tasks", { project_id: pid, title: "Letter", prompt: 'writenow letter.txt we guarantee it\nwr run_check {"quick": true}', mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until(`${quick}.some((e) => e.dataset.state === "running" && e.open && /looking at the letters/.test(e.querySelector("pre").textContent))`, "what it printed, while it runs", 40000);
  ok((await get(`/api/tasks/${id}`)).task.state === "working", "what the quick check prints shows while it still runs");
  await w.shot("quick-check-runs.png");
  const kept = `${w.base}/data/quick-checks/t${id}/kept`;
  mkdirSync(kept, { recursive: true }); writeFileSync(`${kept}/go`, "");
  await b.until(`${quick}.some((e) => e.dataset.state === "found")`, "its end", 40000);
  const found = await b.evaluate(`${quick}.map((e) => [e.querySelector("summary").textContent, e.open, e.querySelector("pre").textContent])`);
  ok(found.length === 1 && /^Quick check: it found something · \d+s$/.test(found[0][0]) && found[0][1] && /letter\.txt:1:we guarantee it/.test(found[0][2]),
    "its start and its end are one line, open, with the file and the line it found", JSON.stringify(found));
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the turn to end");

  await post(`/api/tasks/${id}/prompt`, { text: 'writenow letter.txt we hope so\nwr run_check {"quick": true}' });
  await b.until(`${quick}.some((e) => e.dataset.state === "nothing")`, "a quick check that found nothing", 40000);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the turn to end");
  const clean = await b.evaluate(`(() => { const e = ${quick}.at(-1); return [e.querySelector("summary").textContent, e.open]; })()`);
  ok(/^Quick check: it found nothing in what it looked at/.test(clean[0]) && !/pass|✓|test/i.test(clean[0]) && clean[1] === false,
    "one that found nothing says just that, folded, with no tick", JSON.stringify(clean));
  ok(await b.evaluate(`document.querySelectorAll("#stream .event.check").length`) === 0 && !(await get(`/api/tasks/${id}`)).events.some((e) => e.kind === "check"),
    "neither shows as the project's check");
  await w.shot("quick-check-ends.png");

  // One place on the machine, taken by another task's run: the quick check says that it waits for room, then goes.
  writeFileSync(`${w.base}/settings.toml`, '[machine]\ncommands = "1"\n');
  const busy = (await post("/api/tasks", { project_id: pid, title: "Busy", prompt: 'wrs [["run_check", {"command": "sleep 15"}]]\nsleep 16' })).id;
  await post(`/api/tasks/${busy}/start`);
  await waitFor(async () => (await get(`/api/tasks/${busy}`)).events.some((e) => e.data?.check_try === "running"), "the other task's run", 30000);
  await post(`/api/tasks/${id}/prompt`, { text: 'wr run_check {"quick": true}' });
  await b.until(`${quick}.at(-1)?.dataset.state === "room"`, "the quick check to wait for room", 30000);
  const waits = await b.evaluate(`(() => { const e = ${quick}.at(-1); return [e.querySelector("summary").textContent, e.open]; })()`);
  ok(waits[0] === "Quick check: it waits for room on this machine" && waits[1] === false, "one that waits for room on the machine says so, folded", JSON.stringify(waits));
  await b.until(`/The agent's quick check waits for room: it is next/.test(document.body.innerText)`, "the task to say what waits", 10000);
  await b.until(`${quick}.length === 3 && ${quick}.at(-1).dataset.state === "nothing"`, "it to go by itself, in the same line", 40000);
  ok(true, "it goes by itself when there is room, and its wait and its end are one line");
} catch (e) { await w.done(e); }
await w.done();
