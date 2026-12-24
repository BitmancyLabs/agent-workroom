// seconds: 15
// fits: crates/workroom/web-app/src/task/Newest.tsx
// Finished work that a newer version online changed too, as a person meets it: the finished task's page says so with one
// button; the question names both sides and has the agent combine them; the task is at work again, the project's folder
// stays as it is; asked again meanwhile, the question leads to that task. At every size the answers are whole.
//   node pages-online-clash.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-online-clash");
const { b, ok, get, post, press } = w;
const pid = w.project.id;
const ASK = '[role="alertdialog"]', OFFER = ".behind .base-update";
const task = async (title, prompt) => {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length; }, `${title} to be done`);
  return id;
};
const finish = async (id) => post(`/api/tasks/${id}/merge`, { head: (await get(`/api/tasks/${id}/diff`)).head });
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.settle(); };
const answers = () => b.evaluate(`[...document.querySelectorAll('${ASK} button')].map((x) => x.textContent)`);

try {
  const origin = `${w.base}/origin.git`, seed = `${w.base}/seed`;
  git(w.base, "init", "-q", "--bare", "-b", "main", origin);
  git(w.repo, "remote", "add", "origin", origin);
  git(w.repo, "push", "-q", "-u", "origin", "main");
  git(w.base, "clone", "-q", origin, seed);
  await post(`/api/projects/${pid}/after-finish`, { command: "git push -q origin main" });
  const t = await task("Write the autumn plan", "onclash autumn-plan.txt our plan and theirs\nwritenow autumn-plan.txt our plan");
  fs.writeFileSync(`${seed}/autumn-plan.txt`, "their plan\n");
  git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", "plan, online"); git(seed, "push", "-q", "origin", "main");
  await finish(t);
  await open(t);
  await b.wait(OFFER, 30000);
  const said = await b.text(".behind .said-line");
  ok(/A newer version of this project is online, and it changed the same file as the work finished here, in its own way: autumn-plan\.txt\./.test(said)
    && !/origin|main|commit|merge|conflict/i.test(said) && await b.text(OFFER) === "Combine the two",
    "the finished task's page says what happened in plain words, with one button", said);
  await w.shot("online-clash.png");

  const before = git(w.repo, "rev-parse", "main").trim();
  await b.click(OFFER);
  await b.wait(ASK, 20000);
  const asked = await b.text(ASK);
  ok(/Combine the work finished here with the newest version\?/.test(asked) && /Write the autumn plan/.test(asked) && /You look at the result before it goes in/.test(asked)
    && !/Merge task|origin|commit|conflict/i.test(asked), "the question says what comes of each answer", asked);
  const want = ["Leave it as it is", "Use the newest version", "Have its agent combine them"];
  ok(JSON.stringify(await answers()) === JSON.stringify(want), "its three answers, the way on last", JSON.stringify(await answers()));
  for (const [width, height] of [[1440, 900], [950, 865], [710, 865], [390, 844]]) {
    await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
    await b.settle();
    const out = await b.evaluate(`[...document.querySelectorAll('${ASK}, ${ASK} button')].filter((x) => { const r = x.getBoundingClientRect(); return r.left < 0 || r.right > innerWidth || r.top < 0 || r.bottom > innerHeight || (x.tagName === "BUTTON" && x.scrollWidth > x.clientWidth); }).map((x) => x.textContent.slice(0, 40))`);
    ok(out.length === 0, `the question and its answers are whole at ${width} wide`, JSON.stringify(out));
    await w.shot(`online-clash-ask-${width}.png`);
  }
  await b.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await press("Leave it as it is");
  await b.until(`!document.querySelector('${ASK}') && !document.querySelector('${OFFER}').disabled`, "the question to close", 10000);
  ok((await get(`/api/tasks/${t}`)).task.state === "merged" && git(w.repo, "rev-parse", "main").trim() === before, "left as it is, nothing changed");

  // Asked from a task that stands beside another one's conversation: "Open it" opens the finished task there, and the
  // conversation stays where it is.
  const other = await task("Another", "say hello"), reads = await task("The one being read", "say hello");
  await b.goto(`${w.url}#task-${reads}?beside=task-${other}`);
  await b.wait(`#beside ${OFFER}`, 30000);
  await b.click(`#beside ${OFFER}`);
  await b.wait(ASK, 20000);
  await press("Have its agent combine them");
  await press("Open it", "#toast:not([hidden]) button");
  await b.until(`location.hash === "#task-${reads}?beside=task-${t}"`, "the finished task beside the same conversation", 10000);
  ok(true, "asked from a task beside a conversation, the note's Open it opens the other task there");
  await open(t);
  await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state === "idle" && v.turns.length === 2; }, "the agent to combine the two", 40000);
  await b.until("!!document.querySelector('#act-merge') && !document.querySelector('#act-merge').hidden", "Finish to be offered", 20000);
  ok(git(w.repo, "rev-parse", "main").trim() === before && fs.readFileSync(`${(await get(`/api/tasks/${t}`)).task.worktree}/autumn-plan.txt`, "utf8") === "our plan and theirs\n",
    "the task was taken up again and has the combined work, the project is as it was", await b.text("#stream"));
  ok(/taken up again, to combine the work finished here with the newest version online/.test(await b.text("#stream")) && !(await b.evaluate(`!!document.querySelector('${OFFER}')`)),
    "the conversation says why it is at work again, and offers it no more");
  await w.shot("online-clash-combined.png");

  // From another task's page meanwhile, the same question leads there.
  await open(other);
  await b.wait(OFFER, 30000);
  await b.click(OFFER);
  await b.wait(ASK, 20000);
  ok((await answers()).at(-1) === "Open that task" && /is asked to combine them already/.test(await b.text(ASK)), "asked elsewhere, it is said who is at it", await b.text(ASK));
  await press("Open that task");
  await b.wait(`#t-key[data-id="${t}"]`, 20000);
  ok(true, "and it opens that task");

  await finish(t);
  await waitFor(async () => git(origin, "rev-parse", "main") === git(w.repo, "rev-parse", "main"), "it to go online", 30000);
  ok((await get(`/api/tasks/${t}`)).task.state === "merged", "finished, it is online with the rest");
  await w.done();
} catch (e) { await w.done(e); }
