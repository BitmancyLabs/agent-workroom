// seconds: 10
// "Passed" is said only when nothing in a command failed, as a person sees it: the agent's own run whose tests fail
// before `| tail` shows as failed, with the part that failed; one that cannot be judged whole has a mark of its own,
// neither a pass nor a failure, in the conversation, in the task's head and in its details; and the settings say that
// every part of the check command counts.
//   node pages-every-part.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-every-part");
const { b, ok, get, post } = w;
const pid = w.project.id;
const tried = `[...document.querySelectorAll("#stream .event.tried")]`;
const line = (n) => b.evaluate(`(() => { const e = ${tried}[${n}]; return { state: e.dataset.state, cls: e.className, said: e.querySelector("summary").textContent, why: e.querySelector(".check-why")?.textContent ?? "" }; })()`);
const command = (c) => `wr run_check ${JSON.stringify({ command: c })}`;

try {
  // The person sets a check that cannot be judged whole: a part of it goes on in the background.
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-command", 10000);
  ok(/Every part of it counts/.test(await b.text("#ps-check")) && /\|\| true/.test(await b.text("#ps-check")), "the settings say that every part of the check counts, and how to say that one may fail", await b.text("#ps-check"));
  const CHECK = "sh -c 'exit 3' & echo looked";
  await b.type("#ps-check-command", CHECK);
  await b.click("#ps-check-save");
  await waitFor(async () => (await get("/api/state")).projects.find((x) => x.id === pid)?.check_command === CHECK, "the check to be saved", 10000);

  const prompt = ["writenow a.txt x", "check sh -c 'echo; echo test sums::adds ... FAILED; exit 101'", command("sh -c 'exit 3' & echo looked"), command("printf 'a banned word\\n' | grep -c banned")].join("\n");
  const id = (await post("/api/tasks", { project_id: pid, title: "Parts", prompt, mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until(`!!document.querySelector("#stream .event.check")`, "the project's check to end", 60000);

  const failed = await line(0), unsure = await line(1), passed = await line(2);
  ok(failed.state === "failed" && /\bbad\b/.test(failed.cls) && /^The agent checked its work: 1 failed/.test(failed.said) && /ended with 101, though the last part, `tail -60`, ended with 0/.test(failed.why),
    "the agent's run whose tests fail before a pipe's end shows as failed, and names the part", JSON.stringify(failed));
  ok(unsure.state === "unsure" && /\bask\b/.test(unsure.cls) && !/\b(ok|bad)\b/.test(unsure.cls) && /^The agent checked its work: not known whether it passed/.test(unsure.said) && /in the background/.test(unsure.why),
    "one that cannot be judged whole has a mark of its own, and says why", JSON.stringify(unsure));
  ok(passed.state === "passed" && /all good/.test(passed.said), "one where nothing failed is a pass", JSON.stringify(passed));

  const check = await b.evaluate(`(() => { const e = document.querySelector("#stream .event.check"); return { cls: e.className, said: e.textContent, send: !!e.querySelector(".check-send") }; })()`);
  ok(/\bask\b/.test(check.cls) && !/\b(ok|bad)\b/.test(check.cls) && /^\? It is not known whether the project's check passed/.test(check.said) && !check.send,
    "the project's check has the same mark, and there is no failure to send to the agent", JSON.stringify(check));
  ok(/What you can do:.*finish anyway.*script in the project/.test(check.said), "and says what the person can do: finish anyway, or put its lines into a script", check.said);
  await b.until(`/check not sure/.test(document.body.innerText)`, "the mark in the task's head", 10000);
  ok(!/The check passed|project's check failed|^check (passed|failed)$/m.test(await b.evaluate("document.body.innerText")), "nothing on the task's page says that it passed or failed");
  await w.shot("every-part.png");

  // Every part of this one ends well, and a test of it logs an error on purpose: a pass, with those words beside it.
  await post(`/api/projects/${pid}/check-command`, { command: "echo 'FAILED to open (on purpose)'; echo done" });
  const logs = (await post("/api/tasks", { project_id: pid, title: "Logs", prompt: "writenow b.txt x", mode: "accept-edits" })).id;
  await post(`/api/tasks/${logs}/start`);
  await b.goto(`${w.url}#task-${logs}`);
  await b.wait(`#t-key[data-id="${logs}"]`, 20000);
  await b.until(`!!document.querySelector("#stream .event.check")`, "the second check to end", 60000);
  const pass = await b.evaluate(`(() => { const e = document.querySelector("#stream .event.check"); return { cls: e.className, said: e.querySelector("span").textContent }; })()`);
  ok(/\bok\b/.test(pass.cls) && /^✓ The check passed: its output also names a failure: to open \(on purpose\)/.test(pass.said), "a check whose parts all ended well has passed, and says what its output names", JSON.stringify(pass));
} catch (e) { await w.done(e); }
await w.done();
