// seconds: 15
// fits: crates/workroom/src/engine/notices.rs crates/workroom/src/engine/standing.rs crates/workroom/src/engine/whose_move.rs crates/workroom/web-app/src/lib/words.ts crates/workroom/web-app/src/task/pills.tsx
// A task removed a file that the project changed: its update asks which version to keep with no turn of the agent. The
// page says that the choice waits as it does after a turn, also when a turn was stopped since, until the choice is made.
//   node pages-choice-waits.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-choice-waits");
const { b, ok, get, post } = w;
const CHOOSER = "#choose-versions", WORDS = "Two versions wait for your choice: plan.txt.";
const pill = () => b.evaluate("(() => { const p = document.querySelector('#t-state'); return `${p.textContent}|${p.title}`; })()");
const notices = async () => (await get("/api/notices")).notices.filter((n) => /choose which version/.test(n.title));
// Its card among what needs the person; the side column has a row of the task too.
const card = (id) => `[data-task="${id}"]:has(.need-open)`;
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };

// The task's own page, then the first page's card, which stays open.
async function waits(id, when) {
  await openTask(id);
  await b.until("document.querySelector('#t-state').textContent === 'waits for your choice'", `${when}: the pill`);
  const at = [await pill(), await b.text("#t-note"), await b.text("#d-standing")];
  ok(at[0] === `waits for your choice|${WORDS}` && at[1].trim() === WORDS && at[2] === "Waiting for your choice", `${when}: the task's page says that the choice waits, and for which file`, at.join(" / "));
  ok(await b.evaluate("!document.querySelector('#act-merge').classList.contains('primary')"), `${when}: Finish is not the button that stands out`);
  await b.click("#t-panel"); await b.until("!document.querySelector('.details').checkVisibility()", "the details to be hidden");
  ok(!(await b.evaluate("!!document.querySelector('#t-next')")), `${when}: with the details hidden the head offers no next step over the choice`);
  await b.click("#t-panel"); await b.until("document.querySelector('.details').checkVisibility()", "the details to be back");
  await b.goto(`${w.url}#overview`);
  await b.wait(card(id), 20000);
  const said = await b.text(card(id));
  ok(/Your choice/.test(said) && said.includes(WORDS) && /Choose/.test(said) && !/failed|stopped|replied|finish/i.test(said), `${when}: so does its card, with Choose`, said);
}

const plan = (text) => { fs.writeFileSync(`${w.repo}/plan.txt`, text); git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "plan"); };

try {
  plan("one\n");
  // The check after its turn still runs when the update asks.
  const check = (command) => post(`/api/projects/${w.project.id}/check-command`, { command });
  await check(w.GATE);
  const { id } = await post("/api/tasks", { project_id: w.project.id, title: "Drop the plan", prompt: "helper rm plan.txt\nwritenow own.txt mine" });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === 1; }, "the task's work");
  await w.atGate(id);
  plan("two\n");
  // The first page is open meanwhile: it learns of it by itself.
  await b.goto(`${w.url}#overview`);
  await b.wait(`[data-task="${id}"]`, 20000);
  await post(`/api/tasks/${id}/update`);
  const asked = await get(`/api/tasks/${id}`);
  ok(asked.turns.length === 1 && asked.task.move.choice === WORDS.slice(0, -1), "the update asked with no turn of the agent, and the server says that it waits", JSON.stringify([asked.turns.length, asked.task.move]));
  await b.until(`/Your choice/.test(document.querySelector('${card(id)}')?.innerText ?? '')`, "the open first page to say it");
  // So does the bell, of a question that no turn's end tells of. Its entry opens the task.
  const entry = `#notices [data-notice][data-kind=failed]`;
  await waitFor(async () => (await notices()).length === 1, "the bell's entry of the choice");
  await b.click("#bell");
  await b.wait(entry, 10000);
  const told = await b.text(entry);
  ok(told.includes("Drop the plan: choose which version to keep") && told.includes(WORDS.slice(0, -1)), "the bell says which task waits for a choice, and for which file", told);
  await w.shot("choice-bell.png");
  await b.click(`${entry} button`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  ok(true, "its entry opens the task");
  await waits(id, "with no turn, while a check runs");
  ok((await get(`/api/tasks/${id}`)).check.state === "running", "the check ran all that time");
  await check("");
  await w.openGate(id);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).check.state !== "running", "the check to end");

  await post(`/api/tasks/${id}/prompt`, { text: "say begun\nwaitfor go" });
  await openTask(id);
  await b.until("document.querySelector('#t-state').textContent === 'agent working'", "the pill to say that the agent works");
  await waitFor(async () => (await get(`/api/tasks/${id}`)).events.some((e) => e.kind === "say" && /begun/.test(e.data?.text ?? "")), "the turn to have begun");
  const works = (await get("/api/state")).tasks.find((t) => t.id === id).move;
  ok(works.why === "working" && !works.choice, "while the agent works no choice is said to wait", JSON.stringify(works));
  await post(`/api/tasks/${id}/stop`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.at(-1).state === "stopped"; }, "the turn to be stopped");
  await waits(id, "after a turn that was stopped");
  await w.shot("choice-card.png");

  await b.click(`[data-task="${id}"] .need-open`);
  await b.wait(".ask-versions .choose-version", 20000);
  await w.shot("choice-task.png");
  await b.click(".ask-versions .choose-version");
  await b.wait(`${CHOOSER} [data-file='plan.txt']`, 10000);
  ok(true, "the card's Choose leads to the question, and the dialog opens from there");
  await b.click(`${CHOOSER} [data-pick=mine]`);
  await w.answer("Keep my choice");
  await b.until("!/choice/.test(document.querySelector('#t-state').textContent) && !document.querySelector('.ask-versions .choose-version')", "the choice to be over");
  const after = [await pill(), await b.text("#t-note"), await b.text("#d-standing")].join(" / ");
  ok(!/choice/i.test(after), "once chosen, the task's page says nothing of a choice", after);
  await b.goto(`${w.url}#overview`);
  await b.wait(`[data-task="${id}"]`, 20000);
  await b.until(`!/Your choice/.test(document.querySelector('${card(id)}')?.innerText ?? '')`, "the card to be gone");
  const move = (await get("/api/state")).tasks.find((t) => t.id === id).move;
  ok(!move.choice && move.why !== "choice", "nor does the first page", JSON.stringify(move));
  await w.done();
} catch (e) { await w.done(e); }
