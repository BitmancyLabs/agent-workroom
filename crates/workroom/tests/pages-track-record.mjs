// seconds: 25
// fits: crates/workroom/src/track/* crates/workroom/src/engine/track.rs crates/workroom/web-app/src/pages/AgentPanel.tsx crates/workroom/web-app/src/pages/AgentRecord.tsx crates/workroom/web-app/src/pages/Agents.tsx crates/workroom/web-app/src/lib/trackRecord.ts crates/workroom/web-app/src/lib/agentDraft.ts crates/workroom/web-app/src/lib/agentRuns.ts
// How agents have done, as a person sees it on the Agents page: an agent with work says so on its card in one line and,
// opened, in full; one without says nothing on its card; and work done with no named agent has its own place there. The
// project has no check and no workflow, so nothing speaks of either. Also a removed agent, and every width.
//   node pages-track-record.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { sleep, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-track-record");
const { b, ok, get, post, turn, press, answer } = w;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText.replace(/\\s+/g, " ") ?? ""`);
const there = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const idle = (id) => waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", `task ${id} to rest`);
const task = async (title, prompt, more = {}) => {
  const id = (await post("/api/tasks", { project_id: w.project.id, title, prompt, mode: "accept-edits", ...more })).id;
  await post(`/api/tasks/${id}/start`);
  return id;
};
const finish = async (id) => post(`/api/tasks/${id}/merge`, { head: (await get(`/api/tasks/${id}/diff`)).head });

try {
  const agent = async (name, about) => (await post("/api/orgs/default/agents", { name, about, kind: "claude", model: "", mode: "accept-edits", tools: [], instructions: "Write plainly." })).agent.id;
  const editor = await agent("Careful editor", "Reads a plan before it goes out"), idler = await agent("Night watch", "Has done nothing yet");
  const plan = await task("Write the spring plan", "writenow plan.md spring\ncost 1.25", { agent: editor });
  const list = await task("Sort the guest list", "say sorted\ncost 0.5", { agent: editor });
  const plain = await task("Count the chairs", "say forty\ncost 0.75");
  await Promise.all([plan, list, plain].map(idle));
  await finish(plan);
  await turn(plan, "writenow plan.md summer\ncost 1");
  await finish(plan);

  await b.viewport(1440, 900, false);
  await w.open("agents");
  const card = `.ag-card[data-agent="${editor}"]`;
  await b.until(`!!document.querySelector('${card} .ag-line')`, "the short line on the card", 20000);
  ok(await text(`${card} .ag-line`) === "1 finished, 1 task sent back", "an agent's card says in one line how it has done", await text(`${card} .ag-line`));
  ok(!(await there(`.ag-card[data-agent="${idler}"] .ag-line`)), "a card of an agent that has done nothing says nothing of it");

  await b.click(`${card} .ag-open`);
  await b.wait("#ag-record [data-figure=tasks]", 20000);
  const figure = (name) => text(`#ag-record [data-figure=${name}]`);
  ok(/^Tasks 2 1 finished, 1 still open/.test(await figure("tasks")), "opened, it says how many tasks it had and what became of them", await figure("tasks"));
  ok(/1 time in 1 of 2 tasks/.test(await figure("sent-back")), "how often its work came back, out of how many", await figure("sent-back"));
  ok(/^Follow-ups 1 /.test(await figure("follow-ups")), "the person's later messages are a number of their own", await figure("follow-ups"));
  ok(/\$2\.25 \$2\.75 reported in all/.test(await figure("cost")), "and what a finished task cost", await figure("cost"));
  const why = await b.evaluate("[...document.querySelectorAll('#ag-record [data-reason]')].map((e) => e.dataset.reason + e.innerText.match(/\\d+$/)[0]).join()");
  ok(why === "reopened1", "in a project with no check and no workflow, the only reason there can be is the person's reopening", why);
  const whole = await text("#ag-record");
  ok(!/%|check|commit|score|rank/i.test(whole), "no share, no score and no word of a check", whole.slice(0, 600));
  ok(await there(`#ag-form #ag-name`), "what it is stays there to change, below");

  await b.click("#ag-record [data-name=record-days][data-value='30']");
  await b.until("document.querySelector('#ag-record').dataset.days === '30' && !document.querySelector('#ag-record').ariaBusy", "the last 30 days");
  ok(/^Tasks 2 /.test(await figure("tasks")) && /last 30 days, counted whole/.test(await text("#ag-record")), "the last 30 days can be looked at alone", await figure("tasks"));

  // A change of it, made on the page, has its date and what came before and after.
  await b.type("#ag-instructions", "Write plainly, and briefly.");
  await b.click("#ag-save");
  await b.until("/Instructions/.test(document.querySelector('#ag-record [data-part=changes]')?.innerText ?? '')", "the change to be there", 20000);
  ok(/Finished 1 of 2/.test(await text("[data-block=before]")) && /No work yet/.test(await text("[data-block=after]")), "a change of its instructions has its date, with the work before and after", await text("[data-part=changes]"));

  await b.click(`#ag-record [data-task="${list}"]`);
  await b.wait(`#t-key[data-id="${list}"]`, 20000);
  ok(true, "a task behind the numbers opens");

  await w.open(`agents/default/${idler}`.split("/")[0]);
  await b.click(`.ag-card[data-agent="${idler}"] .ag-open`);
  await b.wait("#ag-record .rec-none", 20000);
  ok(/No task yet/.test(await text("#ag-record")) && !(await there("#ag-record [data-figure]")), "an agent with no work says so, with no row of zeros", await text("#ag-record"));

  // Work with no named agent, under the agents, by its login.
  await b.wait("#other-work .rec-open", 20000);
  ok(/1 open/.test(await text("#other-work .rec-line")), "work with no named agent has a card under the agents", await text("#other-work"));
  await b.click("#other-work .rec-open");
  await b.until("/login/.test(location.hash) && !!document.querySelector('#ag-record [data-figure=tasks]')", "its record", 20000);
  ok(/Count the chairs/.test(await text("#ag-record [data-part=tasks]")) && !(await there("#ag-form")) && /not known/.test(await figure("cost")),
    "it has the same record; with nothing finished, the cost for each finished task is not known", await text("#ag-record"));
  await b.reload(); await b.wait("#ag-record [data-figure=tasks]", 20000);
  ok(true, "its address opens it again");

  for (const [width, height, phone] of [[2300, 1200, false], [950, 900, false], [710, 900, false], [390, 844, true]]) {
    await b.viewport(width, height, phone);
    for (const at of [`agents/default/${editor}`, "agents"]) {
      await b.goto(`${w.url}#${at}`); await b.reload();
      await b.wait(at === "agents" ? "#other-work .rec-open" : "#ag-record [data-part=tasks]", 20000);
      // On a phone the panel slides in from the side: look at it once nothing moves any more.
      await b.until("document.getAnimations().every((a) => a.playState !== 'running' || a.effect?.getTiming().iterations === Infinity)", "the panel to be in its place", 20000);
      const off = await b.evaluate("[...document.querySelectorAll('#ag-record *')].filter((e) => e.getBoundingClientRect().right > innerWidth + 1).length");
      ok(await w.fits() && off === 0, `at ${width} wide nothing runs off the side (${at === "agents" ? "the list" : "an agent"})`, String(off));
      await w.shot(`track-${at === "agents" ? "list" : "agent"}-${width}.png`);
    }
  }

  // In one column the record opens above the card that was pressed, and is brought to where the person looks.
  await b.viewport(950, 700, false);
  await b.goto(`${w.url}#agents`); await b.reload();
  await b.wait("#other-work .rec-open", 20000);
  await b.evaluate("document.querySelector('#other-work .rec-open').scrollIntoView({ block: 'start' })");
  await b.click("#other-work .rec-open");
  await b.wait("#ag-record [data-figure=tasks]", 20000);
  const top = await b.evaluate("document.querySelector('#ag-panel').getBoundingClientRect().top");
  ok(top >= 0 && top < 500, "a record opened from a card far down begins on screen", String(top));

  // Saved from far down in it, an agent stays where the person is; and how it starts is one of its changes.
  const file = (await get("/api/orgs/default/agents")).agents.find((a) => a.id === editor);
  await b.goto(`${w.url}#agents/default/${editor}`); await b.reload();
  await b.wait("#ag-record [data-part=tasks]", 20000);
  await b.type("#ag-instructions", "Write plainly, and very briefly.");
  await b.evaluate("document.querySelector('#ag-instructions').scrollIntoView({ block: 'center' })");
  const at = () => b.evaluate("Math.round(document.querySelector('#ag-panel').getBoundingClientRect().top)");
  const there0 = await at();
  await b.click("#ag-save");
  await waitFor(async () => (await get("/api/orgs/default/agents")).agents.find((a) => a.id === editor).instructions.includes("very"), "the agent to be saved");
  await b.until("/Saved\\./.test(document.querySelector('#ag-form')?.innerText ?? '')", "the page to say so", 20000);
  await sleep(500);
  const there1 = await at();
  // The record above the form may have grown by the line of this change.
  ok(there0 < -200 && Math.abs(there1 - there0) < 120, "saving an agent leaves the page where it is", `${there0} ${there1}`);
  await post(`/api/orgs/default/agents/${editor}`, { ...file, instructions: "Write plainly, and very briefly.", mode: "plan" });
  await b.reload();
  await b.until("/What it may do without asking: nothing, it plans first \\(was change files in its own copy\\)/.test(document.querySelector('#ag-record [data-part=changes]')?.innerText ?? '')", "the change of what it may do", 20000);
  ok(true, "what it may do without asking is a change of it, in plain words");

  // A file that could never be read is an agent with nothing done yet.
  fs.writeFileSync(path.join(path.dirname(file.file), "spoilt.md"), "---\nname: Spoilt\nkind: nosuch\n---\nx\n");
  await b.goto(`${w.url}#agents/default/spoilt`); await b.reload();
  await b.wait("#ag-record .rec-none", 20000);
  ok(!/didn.t load/.test(await text("#ag-panel")), "an agent whose file can't be read has no record yet, and no error of it", await text("#ag-panel"));
  fs.rmSync(path.join(path.dirname(file.file), "spoilt.md"));

  // Removed: its numbers stay, apart from a new one of the same name.
  await b.viewport(1440, 900, false);
  await b.goto(`${w.url}#agents/default/${editor}`); await b.reload();
  await b.wait("#ag-form .ag-remove", 20000);
  await b.click("#ag-form .ag-remove");
  await answer("Remove it");
  await b.wait("#gone-agents .rec-open", 20000);
  await agent("Careful editor", "The new one");
  await b.reload(); await b.wait(`${card}`, 20000); await b.wait("#gone-agents .rec-open", 20000);
  ok(!(await there(`${card} .ag-line`)) && /1 finished, 1 task sent back/.test(await text("#gone-agents")), "a removed agent keeps its numbers, and a new one of its name starts with none", await text("#gone-agents"));
  await b.click("#gone-agents .rec-open");
  await b.wait("#ag-record [data-figure=tasks]", 20000);
  ok(/^Tasks 2 /.test(await figure("tasks")), "and its record still opens", await figure("tasks"));

  // Its project goes to another organization: the work counts here still, and what it is called goes along.
  await post("/api/orgs", { id: "press", name: "Press" });
  await post(`/api/projects/${w.project.id}/settings`, { key: "org", value: "press" });
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");
  await b.goto(`${w.url}#agents`); await b.reload();
  await b.wait("#gone-agents .rec-open", 20000);
  await b.click("#gone-agents .rec-open");
  await b.wait("#ag-record [data-part=tasks]", 20000);
  const gone = await text("#ag-record [data-part=tasks]");
  ok(gone.includes(`#${plan}, in another organization now`) && !/spring plan|guest list/.test(gone) && await b.evaluate(`document.querySelector('#ag-record [data-task="${plan}"]').disabled`)
    && /^Tasks 2 /.test(await figure("tasks")), "a task that is in another organization by now counts, by its number alone, and is not opened from here", gone);
  await w.shot("track-elsewhere.png");
} catch (e) { await w.done(e); }
await w.done();
