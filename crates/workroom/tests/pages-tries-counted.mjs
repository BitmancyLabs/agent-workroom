// seconds: 30
// fits: crates/workroom/web-app/src/pages/AgentRecord.tsx crates/workroom/web-app/src/lib/trackRecord.ts crates/workroom/src/track/count.rs
// What the choices say in an agent's record: after two works where one attempt was kept and one where none was, the record
// says in one line how often it was given beside others and how often it was kept. The attempts that were only compared
// are no dropped tasks, and what they cost is said by itself. An agent that was never compared has no such line.
//   node pages-tries-counted.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-counted");
const { b, ok, get, post, fits } = w;
const pid = w.project.id;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText.replace(/\\s+/g, " ").trim() ?? ""`);
const there = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const idle = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length; }, `task ${id} to rest`);
const agent = async (name) => (await post("/api/orgs/default/agents", { name, about: "Writes", kind: "claude", mode: "accept-edits", instructions: "Write plainly." })).agent.id;

try {
  const ada = await agent("Ada"), ben = await agent("Ben"), cleo = await agent("Cleo");
  const alone = (await post("/api/tasks", { project_id: pid, title: "Count the chairs", agent: cleo, prompt: "say forty\ncost 0.75" })).id;
  await post(`/api/tasks/${alone}/start`);
  for (const [title, keep] of [["Name the shop", 0], ["Write the sign", 1], ["Write the menu", null]]) {
    const made = await post(`/api/projects/${pid}/tries`, { title, prompt: "say done\ncost 1.2", attempts: [{ agent: ada }, { agent: ben }] });
    const t = made.attempts.map((a) => a.task), at = `/api/projects/${pid}/tries/${made.id}`;
    await post(`${at}/start`);
    for (const x of t) await idle(x);
    await (keep === null ? post(`${at}/none`) : post(`${at}/keep`, { task: t[keep] }));
    const gone = t.filter((_, i) => i !== keep);
    await waitFor(async () => (await Promise.all(gone.map((x) => get(`/api/tasks/${x}`)))).every((v) => v.task.state === "discarded"), "the others to be discarded");
  }
  await idle(alone);

  const record = async (id) => {
    await w.open("agents");
    await b.click(`.ag-card[data-agent="${id}"] .ag-open`);
    await b.wait("#ag-record [data-figure=tasks]", 20000);
  };
  await b.viewport(1440, 900, false);
  await record(ada);
  ok((await text("#rec-given")) === "Given beside others: 2 times, kept 1; none was kept 1 time", "the record says how often it was given beside others and kept, and where none was", await text("#rec-given"));
  const tasks = await text("#ag-record [data-figure=tasks]");
  ok(/^Tasks 1 /.test(tasks) && !/dropped/.test(tasks), "what was only compared is no task, and none is dropped", tasks);
  const cost = await text("#ag-record [data-cost=not-kept]");
  ok(/attempts that were not kept: \$2\.40/.test(cost) && !/trials/.test(cost), "what they cost is said by itself", cost);
  const given = await text("#ag-record [data-given]");
  ok(/Given beside others: 2 times, kept 1/.test(given), "the program and model say the same of their part", given);
  const colours = await b.evaluate("document.querySelectorAll('#rec-given [class*=\"wb-s-\"], #rec-given[class*=\"wb-s-\"]').length");
  const whole = await text("#ag-record");
  ok(colours === 0 && !/%|score|rank|best|\bwon\b/i.test(whole), "with no share, no rank and no colour", whole.slice(0, 900));

  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${JSON.stringify(theme)})`);
    await b.reload(); await b.wait("#rec-given", 20000);
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641); await b.settle();
      ok(await fits(), `the record at ${width} px, ${theme}: nothing runs off`);
      await b.evaluate("document.querySelector('#ag-record').scrollIntoView({ block: 'start' })");
      await w.shot(`tries-counted-${width}-${theme}.png`);
    }
    await b.viewport(1440, 900, false);
  }

  await record(cleo);
  ok(!(await there("#rec-given")) && !(await there("[data-given]")) && !(await there("[data-cost=not-kept]")), "an agent that was never given beside others has no such line", await text("#ag-record"));
} catch (e) { await w.done(e); }
await w.done();
