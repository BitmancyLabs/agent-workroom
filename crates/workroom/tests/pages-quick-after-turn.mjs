// seconds: 20
// fits: crates/workroom/src/engine/quick_after.rs crates/workroom/web-app/src/views/settings/ProjectCheck.tsx crates/workroom/web-app/src/task/pills.tsx
// The quick check after each turn and the check at Finish, as a person sets it and sees it: chosen in the project's
// settings, which offer it only with both commands there; the task and the list of tasks say in plain words which of the
// two the work has had, never with a check's words or its green; and Finish starts the check and waits for it.
//   node pages-quick-after-turn.mjs WORKROOM [PICTURE-FOLDER]
import { writeFileSync, readdirSync, existsSync } from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-quick-after-turn");
const { b, ok, get, post } = w;
const pid = w.project.id;
const project = async () => (await get("/api/state")).projects.find((x) => x.id === pid);
const quick = `[...document.querySelectorAll("#stream .event.quick")]`;
// It finds a word, and says nothing the stand-in agent would take as a step.
const LOOK = `! xargs -0 grep -Hn guarantee -- < "$WORKROOM_CHANGED_FILES"`;
// The check of all the work stands at a gate, so that the page is seen while Finish waits for it.
const ALL = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go; echo all read";

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-when", 10000);
  const offered = `!document.querySelector("#ps-check-when [value=finish]").disabled`;
  ok(!(await b.evaluate(offered)) && await b.evaluate(`document.querySelector("#ps-check-when").value`) === "turn", "without a check and a quick check, the check cannot be left to Finish");
  await b.type("#ps-check-command", ALL);
  await b.type("#ps-check-quick", LOOK);
  await b.until(offered, "it to be offered once both are written", 10000);
  await b.evaluate(`(() => { const s = document.querySelector("#ps-check-when"); s.value = "finish"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await b.click("#ps-check-save");
  await waitFor(async () => (await project())?.check_when === "finish", "the choice to be saved", 10000);
  ok(/quick check after each turn, and the check when you press Finish/.test(await b.text("#toast")), "with both it is chosen and saved, and said in plain words", await b.text("#toast"));
  await w.shot("quick-after-settings.png");
  await b.click("#ps-close");
  await b.until(`/runs at Finish, the quick check after each turn/.test(document.querySelector("#project-table .p-check")?.innerText ?? "")`, "the project's row to say when they run", 10000);

  const make = async (title, prompt) => {
    const id = (await post("/api/tasks", { project_id: pid, title, prompt, mode: "accept-edits" })).id;
    await post(`/api/tasks/${id}/start`);
    return id;
  };
  const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };
  const id = await make("Letter", "writenow letter.txt we hope so");
  await open(id);
  await b.until(`/found nothing/.test(document.querySelector("#t-quick")?.textContent ?? "")`, "the task to say what the quick check found", 40000);
  const head = await b.evaluate(`[document.querySelector("#t-quick").textContent, document.querySelector("#t-check").textContent, document.querySelectorAll("#t-quick .pill, #t-quick .ok").length]`);
  ok(head[0] === "Quick check found nothing; the full check runs when you press Finish" && head[1] === "" && head[2] === 0,
    "the task says which of the two it has had, in words, with nothing in the check's place", JSON.stringify(head));
  const block = await b.evaluate(`(() => { const e = ${quick}.at(-1); return [e.querySelector("summary").textContent, e.className]; })()`);
  ok(/^Quick check after this turn: it found nothing in what it looked at/.test(block[0]) && !/pass|✓/i.test(block[0]) && !/\bok\b/.test(block[1])
    && await b.evaluate(`document.querySelectorAll("#stream .event.check").length`) === 0, "so does the conversation, and none of it as a check", JSON.stringify(block));
  await w.shot("quick-after-task.png");

  // What it found, once the agent is sent it no more, is the person's to send.
  await post(`/api/projects/${pid}/check-command`, { command: ALL, fix_rounds: 0 });
  const bad = await make("Offer", "writenow offer.txt we guarantee it");
  await open(bad);
  await b.until(`!!document.querySelector("#stream .quick-send")`, "what it found to be there to send", 40000);
  await b.until(`/found something; the full check runs/.test(document.querySelector("#t-quick")?.textContent ?? "")`, "the task to say what the quick check found", 10000);
  const who = `(document.querySelector("#stream .quick-who")?.textContent ?? "")`;
  await b.until(`${who} !== ""`, "it to say who has it", 10000);
  ok(await b.text("#stream .quick-who") === "Not sent to the agent: this project's settings say not to send back what a check found.", "what it found says who has it, with a button to send it", await b.text("#stream .quick-who"));
  await b.click("#stream .quick-send");
  await waitFor(async () => (await get(`/api/tasks/${bad}`)).events.some((e) => e.kind === "prompt" && /quick check/.test(e.data.text)), "the agent to have it", 20000);
  ok(true, "pressed, the agent has it");

  await b.goto(`${w.url}#tasks`);
  const cell = `document.querySelector('#task-table tr[data-task="${id}"] .t-check')`;
  await b.until(`/quick check/.test(${cell}?.textContent ?? "")`, "the list to say it", 10000);
  const row = await b.evaluate(`[${cell}.textContent, ${cell}.querySelector(".pill").className, ${cell}.querySelector(".pill").title]`);
  ok(row[0] === "quick check found nothing" && !/\bok\b/.test(row[1]) && /the full check runs when you press Finish/.test(row[2]), "in the list it is a quick check, and not green", JSON.stringify(row));

  // Finish, as a person presses it: the task waits in the line for the check that starts, then goes in.
  await open(id);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/First the project's full check runs on exactly this work, and the task waits in line for it/.test(asked), "the question says that the check comes first and the task waits for it", asked);
  await w.answer("Add to main");
  await b.until(`document.querySelector("[data-place-in-line]")?.innerText.includes("In line to finish: waits for its check")`, "the task to say what it waits for", 15000);
  await b.until(`/check running/.test(document.querySelector("#t-check")?.textContent ?? "")`, "the task to say that its check runs", 10000);
  ok(await b.evaluate(`!document.querySelector("#t-quick")`), "pressing Finish starts the check, and the task waits in the line for it", await b.text("#t-check"));
  await w.shot("quick-after-finish.png");
  const gates = () => readdirSync(`${w.base}/data/checks`).filter((d) => d.startsWith("c")).map((d) => `${w.base}/data/checks/${d}/work`).filter((d) => existsSync(`${d}/at-gate`));
  await waitFor(async () => gates().length === 1, "the check at its gate", 20000);
  writeFileSync(`${gates()[0]}/go`, "");
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "merged", "the work to go in", 30000);
  ok((await get(`/api/tasks/${id}`)).check.state === "passed", "the check passed and the work went in by itself");

  // The quick check is taken away in the settings: the check stays at Finish, and the words say what runs when.
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-when", 10000);
  await b.evaluate(`document.querySelector("#ps-check-quick").focus()`);
  await b.type("#ps-check-quick", "");
  await b.until(`/There is no quick check, so nothing runs after a turn/.test(document.querySelector("#ps-check").innerText)`, "the settings to say what is left", 10000);
  await b.click("#ps-check-save");
  await waitFor(async () => (await project())?.quick_check === "", "the quick check to be gone", 10000);
  ok((await project()).check_when === "finish" && /With no quick check, nothing runs after a turn/.test(await b.text("#toast")), "with the quick check gone the check stays at Finish, and that is said", await b.text("#toast"));
  await b.click("#ps-close");
  await b.until(`/runs at Finish, and with no quick check nothing after a turn/.test(document.querySelector("#project-table .p-check")?.innerText ?? "")`, "the project's row to say so", 10000);
} catch (e) { await w.done(e); }
await w.done();
