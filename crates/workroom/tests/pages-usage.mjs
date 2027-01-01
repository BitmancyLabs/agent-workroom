// seconds: 15
// What a person sees of the use of turns that were cut: a turn stopped from the page keeps its cost, in the task's
// details, under Usage and budgets and against a budget, also after Workroom was started again; and a turn whose use
// nobody can say is "not known", never $0, with the budget saying that more was used than it shows.
//   node pages-usage.mjs WORKROOM [PICTURE-FOLDER]
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-usage");
const { b, ok, get, post } = w;
const said = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.textContent ?? ""`);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };
const stop = async (id) => {
  await b.until("!document.querySelector('#act-stop').hidden", "Stop to be offered", 20000);
  await b.click("#act-stop");
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the turn to end");
};

try {
  await post("/api/accounts", { id: "quiet", label: "Says no use", kind: "acp", program: path.join(import.meta.dirname, "fake_acp.py"), args: "acp", egress: "", offer: true });
  // Over all time: a month may end while this runs.
  await post("/api/budgets", { id: "team-all", scope: "org:default", measure: "usd", limit: 10, period: "total" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await b.viewport(1280, 900, false);

  const cut = (await post("/api/tasks", { project_id: w.project.id, title: "Sort the spring photos", prompt: "call 2.5\nsleep 120" })).id;
  await post(`/api/tasks/${cut}/start`);
  await waitFor(async () => (await get(`/api/tasks/${cut}`)).turns[0]?.cost_usd > 2.4, "the running turn to be counted", 20000);
  await open(cut);
  await b.until("/\\$2\\.50/.test(document.querySelector('#d-cost')?.textContent ?? '')", "the cost of the running turn", 20000);
  ok((await get(`/api/tasks/${cut}`)).task.state === "working", "a task's details show what its turn has cost while it still runs");
  await stop(cut);
  await b.reload(); await b.wait(`#t-key[data-id="${cut}"]`, 20000);
  await b.until("!!document.querySelector('#d-cost')", "the cost", 10000);
  ok(await said("#d-cost") === "$2.50", "stopped from the page, the turn keeps its cost", await said("#d-cost"));

  const quiet = (await post("/api/tasks", { project_id: w.project.id, title: "On an agent that says no use", prompt: "bash make it", kind: "quiet" })).id;
  await post(`/api/tasks/${quiet}/start`);
  await waitFor(async () => (await get(`/api/tasks/${quiet}`)).permissions.length, "its question");
  await open(quiet);
  await stop(quiet);
  await b.until("!!document.querySelector('#d-cost')", "the cost", 10000);
  ok(await said("#d-cost") === "not known", "a task whose agent says no use has a cost that is not known, not $0", await said("#d-cost"));
  ok(/reported no cost/.test(await said("#d-cost-why")), "and the reason stands under it, with no pointer needed", await said("#d-cost-why"));

  await w.restart();
  for (const [width, height, phone] of [[2300, 1200, false], [1280, 900, false], [950, 865, false], [710, 865, false], [390, 844, true]]) {
    await b.viewport(width, height, phone);
    await b.goto(`${w.url}#usage`); await b.reload();
    const row = "#budget-list li[data-budget=team-all]";
    await b.until(`!!document.querySelector("${row} [data-not-known=quiet]") && /quiet/.test(document.querySelector("#usage-breakdown")?.innerText ?? "")`, "the budget and the breakdown", 20000);
    // The sums above them are an answer of their own, which may come after both.
    await b.until("!/Loading/.test(document.querySelector('#view-usage').innerText)", "the sums", 20000);
    const page = await b.text("#view-usage"), budget = await b.text(row), table = await b.text("#usage-breakdown");
    ok(/\$2\.50/.test(page) && /1 turn not known, so more was used/.test(page), `at ${width} wide, the spend has the cut turn in it, and says that one turn is not known`, page.slice(0, 500));
    ok(/\$2\.50 of \$10\.00/.test(budget) && /What 1 turn of quiet used is not known, so more was used than this shows/.test(budget),
      `at ${width} wide, the budget counts the cut turn and says it cannot count the other`, budget);
    ok(/quiet[\s\S]*not known/.test(table) && !/\$0\.00/.test(page), `at ${width} wide, the account's spend is not known, and nothing says $0`, table);
    const why = await b.text("#usage-not-known");
    ok(/Tokens of 1 turn of quiet/.test(why) && /Cost of 1 turn of quiet/.test(why) && why.length > 160, `at ${width} wide, the page says why the turn's tokens and cost are not known`, why);
    ok(await b.evaluate("document.documentElement.scrollWidth <= innerWidth"), `at ${width} wide, nothing is wider than the page`);
    await w.shot(`usage-${width}.png`);
    await b.evaluate("document.querySelector('#usage-not-known').scrollIntoView({ block: 'center' })");
    await w.shot(`usage-why-${width}.png`);
  }
} catch (e) { await w.done(e); }
await w.done();
