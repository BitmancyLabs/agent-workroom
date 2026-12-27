// A failed check, as a person sees it: its line names the tests that failed, Workroom says it sent the failure to the
// agent, the agent fixes it and the next check passes; with no rounds the check offers a button that sends it; and the
// project's settings have how many times in a row, and what the check may use.
//   node pages-check-fix.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-check-fix");
const { b, ok, get, post } = w;
const pid = w.project.id;
const repo = w.project.path;
// The sample project's tests, in pytest's words: they fail while calc.txt says "bug", and print a line the stand-in
// agent takes as a step (it writes calc.txt fixed).
fs.writeFileSync(path.join(repo, "check.sh"), 'if grep -q bug calc.txt 2>/dev/null; then echo "FAILED tests/test_calc.py::test_add - assert 3 == 4"; echo "writenow calc.txt fixed"; exit 1; fi; echo "1 passed"\n');
execFileSync("git", ["-C", repo, "add", "-A"]);
execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "tests"]);
const checks = (v) => v.events.filter((e) => e.kind === "check" && e.data.state !== "running").map((e) => e.data);

try {
  // The settings: a failure goes back twice in a row unless the person says otherwise; nothing more is used.
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-command", 10000);
  ok(await b.evaluate("document.querySelector('#ps-check-fix').value") === "2"
    && await b.evaluate("document.querySelector('#ps-check-nested').checked") === false
    && await b.evaluate("document.querySelector('#ps-check-browsers').checked") === false
    && /When the check fails/.test(await b.text("#ps-check")) && /uses your agent's usage/.test(await b.text("#ps-check"))
    && await b.evaluate("document.querySelector('#ps-check-fix').selectedOptions[0].textContent") === "Agent tries up to 2 more times (the default)"
    && await b.evaluate("[...document.querySelectorAll('#ps-check .setting')].map((e) => e.dataset.key).slice(0, 2).join()") === "check.command,check.fix",
  "the check's settings say, right under the command, that a failure goes back to the agent up to 2 times by default, and that it uses no sandbox or browser of its own",
  await b.text("#ps-check"));
  await b.type("#ps-check-command", "sh check.sh");
  await b.click("#ps-check-browsers");
  await b.click("#ps-check-save");
  await waitFor(async () => { const p = (await get("/api/state")).projects.find((x) => x.id === pid); return p?.check_command === "sh check.sh" && p?.check_needs === "browsers"; }, "the check to be saved", 10000);
  ok(true, "the check is saved with what it may use");
  await w.shot("check-fix-settings.png");
  // What is changed between a Save and the page's next reading of the project stays, and is saved next: the page's answers
  // are held back here, as on a slow line. (The card was drawn anew with what had been saved, and the change was gone.)
  await b.until("document.querySelector('#ps-check-save').disabled", "the page to have read what was saved");
  await b.evaluate(`(() => { const real = window.asBefore = window.fetch; const free = new Promise((go) => { window.letGo = go; });
    window.fetch = async (...a) => { const r = await real(...a); if (String(a[0]?.url ?? a[0]).includes("/api/state")) await free; return r; }; })()`);
  await b.type("#ps-check-prepare", "true");
  await b.click("#ps-check-save");
  await waitFor(async () => (await get("/api/state")).projects.find((x) => x.id === pid)?.check_prepare === "true", "the prepare step to be saved", 10000);
  await b.click("#ps-check-browsers");
  await b.type("#ps-check-prepare", "");
  await b.type("#ps-instructions-text", "Prices are in euros.");
  await b.click("#ps-instructions-save");
  await waitFor(async () => (await get("/api/state")).projects.find((x) => x.id === pid)?.instructions === "Prices are in euros.", "the instructions to be saved", 10000);
  await b.type("#ps-instructions-text", "Prices are in euros. Ask before a change.");
  // Set elsewhere meanwhile (another window, the terminal): the card shows that too once the page has read it.
  await post(`/api/projects/${pid}/check-command`, { command: "sh ./check.sh", prepare: "true" });
  await b.evaluate("window.letGo(); 1");
  await b.until("document.querySelector('#ps-check-command').value === 'sh ./check.sh'", "the card to show what was set elsewhere");
  const kept = await b.evaluate("[document.querySelector('#ps-check-browsers').checked, document.querySelector('#ps-check-prepare').value, document.querySelector('#ps-instructions-text').value, document.querySelector('#ps-check-save').disabled, document.querySelector('#ps-instructions-save').disabled].join('|')");
  ok(kept === "false||Prices are in euros. Ask before a change.|false|false", "what is changed while a Save is under way stays as the person left it, with its Save on, and a change made elsewhere shows beside it", kept);
  await b.evaluate("window.fetch = window.asBefore; 1");
  await b.click("#ps-check-save");
  await waitFor(async () => { const p = (await get("/api/state")).projects.find((x) => x.id === pid); return p?.check_needs === "" && !p.check_prepare && p.check_command === "sh ./check.sh"; }, "browsers to be taken back", 10000);
  // Changed and put back by hand is no change: what is set elsewhere then shows, and no later Save writes the old value over it.
  await b.until("document.querySelector('#ps-check-save').disabled", "the page to have read what was saved");
  await b.settle(); // the page may show what was saved a moment before the Save itself is over
  await b.type("#ps-check-prepare", "false");
  await b.type("#ps-check-prepare", "");
  await post(`/api/projects/${pid}/check-command`, { command: "sh check.sh", prepare: "true" });
  await b.until("document.querySelector('#ps-check-command').value === 'sh check.sh'", "the card to show the command set elsewhere");
  ok(await b.evaluate("document.querySelector('#ps-check-prepare').value === 'true' && document.querySelector('#ps-check-save').disabled"), "a value changed and put back by hand follows what is set elsewhere, and there is nothing to save");
  await post(`/api/projects/${pid}/check-command`, { command: "sh check.sh", prepare: "" });

  // A task whose work fails the check: Workroom sends it back, the agent fixes it, the check passes.
  const id = (await post("/api/tasks", { project_id: pid, title: "Calc", prompt: "writenow calc.txt bug", mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && checks(v).at(-1)?.state === "passed"; }, "the check to pass after the fix", 60000);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("document.querySelectorAll('#stream .event.check').length >= 2", "both checks in the conversation");
  const first = await b.text("#stream .event.check");
  ok(/The project's check failed/.test(first) && /1 test failed: tests\/test_calc\.py::test_add/.test(first)
    && await b.evaluate("document.querySelector('#stream .event.check .check-failing li')?.textContent") === "tests/test_calc.py::test_add",
  "the failed check's line names the test that failed, listed below it", first);
  const stream = await b.text("#stream");
  const who = await b.text("#stream .event.check .check-who");
  ok(/^The agent has it: Workroom sent it to fix \(1 of 2 in a row\)/.test(who) && /The check passed/.test(stream)
    && !/Workroom is running the project's check/.test(stream)
    && !(await b.evaluate("!!document.querySelector('#stream .check-send')")),
  "the failed check says in its own block that the agent has it, and the next check passed; a check already sent has no button, and no running line is left", `${who} | ${stream.slice(-1500)}`);
  await w.shot("check-fix-sent.png");

  // No rounds: the failed check offers to send it, and where the check is set.
  await post(`/api/projects/${pid}/check-command`, { command: "sh check.sh", fix_rounds: 0 });
  const id2 = (await post("/api/tasks", { project_id: pid, title: "Calc again", prompt: "writenow calc.txt bug", mode: "accept-edits" })).id;
  await post(`/api/tasks/${id2}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id2}`); return v.task.state === "idle" && checks(v).length === 1; }, "the failed check");
  await b.goto(`${w.url}#task-${id2}`);
  await b.wait(`#t-key[data-id="${id2}"]`, 20000);
  await b.wait("#stream .check-send", 20000);
  ok(/Where the check is set/.test(await b.text("#stream .event.check"))
    && /^Not sent to the agent: this project's settings say not to send a failed check back/.test(await b.text("#stream .event.check .check-who")),
  "a failed check that was not sent says so and why, offers the button, and says where the check is set", await b.text("#stream .event.check"));
  await w.shot("check-fix-button.png");
  await b.click("#stream .check-send");
  await waitFor(async () => { const v = await get(`/api/tasks/${id2}`); return v.task.state === "idle" && checks(v).at(-1)?.state === "passed"; }, "the agent's fix and a check that passed", 60000);
  const v2 = await get(`/api/tasks/${id2}`);
  ok(v2.events.filter((e) => e.kind === "prompt" && e.data.by === "person").at(-1)?.data.text.includes("- tests/test_calc.py::test_add"),
    "the button sent the agent the failed tests as the person's message, and the agent's fix passed");
  // The agent's own runs of a check: one folded line each, how it went first, the command below.
  await post(`/api/tasks/${id2}/prompt`, { text: 'wr run_check {"command": "sh check.sh"}' });
  await b.until("[...document.querySelectorAll('#stream .event.tried summary')].some((e) => /all good/.test(e.textContent))", "the agent's own check", 40000);
  const tried = await b.evaluate("[...document.querySelectorAll('#stream .event.tried')].map((e) => [e.querySelector('summary').textContent, e.open, e.querySelector('pre').textContent])");
  ok(tried.length === 1 && /^The agent checked its work: all good · \d+s$/.test(tried[0][0]) && tried[0][1] === false
    && tried[0][2].startsWith("$ sh check.sh") && !/The agent runs a check/.test(await b.text("#stream")),
  "the agent's own check is one folded line, saying how it went and how long, with the command inside", JSON.stringify(tried));
  // Two at once: the second says that it waits for the one before it, then both are done, each on its own line.
  await post(`/api/tasks/${id2}/prompt`, { text: 'wrs [["run_check", {"command": "sleep 9"}], ["run_check", {"command": "echo two"}]]\nwr wait_for {"run": 3, "seconds": 15}' });
  const lines = () => b.evaluate("[...document.querySelectorAll('#stream .event.tried summary')].map((e) => e.textContent).slice(1)");
  // The first one's line comes when it begins, which on a slow computer is after the second has said that it waits.
  await b.until("((all) => all.some((t) => /waits/.test(t)) && all.some((t) => /is checking/.test(t)))([...document.querySelectorAll('#stream .event.tried summary')].map((e) => e.textContent))", "the first check to run and the second to wait", 40000);
  const now = await lines();
  ok(now.length === 2 && now.includes("The agent is checking its work…") && now.includes("The agent asked for another check: it waits until the one before it is done"),
    "a second check says that it waits, and for what", JSON.stringify(now));
  await w.shot("check-waits.png");
  await b.until("[...document.querySelectorAll('#stream .event.tried summary')].filter((e) => /all good/.test(e.textContent)).length === 3", "both checks to end", 40000);
  ok((await lines()).length === 2, "each check stays one line when it is done", JSON.stringify(await lines()));
  await b.click("#stream .check-settings");
  await b.wait("#ps-check", 10000);
  ok(true, "Where the check is set opens the project's check settings");
} catch (e) { await w.done(e); }
await w.done();
