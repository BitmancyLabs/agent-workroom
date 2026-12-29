// seconds: 12
// fits: crates/workroom/src/engine/plan_usage/from_turn.rs crates/workroom/web-app/src/pages/account-reported.tsx
// How much of a plan a running turn says is used, on the open Accounts page: it comes by itself, beside the numbers the
// program gave outside the sandbox and named as a turn's. The program is not asked again for it, also when its own answer
// is so old that reading the list would ask it.
//   node pages-plan-from-turn.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const login = (base) => `${base}/person/.claude`;
let clock;
const w = await startWorkroom("pages-plan-from-turn", { env: (base) => {
  fs.mkdirSync(login(base), { recursive: true });
  fs.writeFileSync(`${login(base)}/.credentials.json`, "made-up sign-in\n");
  fs.writeFileSync(`${login(base)}/plan-usage.json`,
    JSON.stringify({ rate_limits: { seven_day: { utilization: 40, resets_at: "2099-01-01T00:00:00Z" } } }));
  fs.writeFileSync(clock = `${base}/clock`, "0");
  return { HOME: `${base}/person`, WORKROOM_AGENT_LOGIN_FILE: undefined, WORKROOM_TEST_CLOCK_FILE: clock };
} });
const { b, ok, get, post } = w;
const ROW = "#account-list li[data-account=claude]", SAID = `${ROW} [data-from-turn]`;
const asked = () => fs.readFileSync(`${login(w.base)}/plan-asked`, "utf8");

try {
  // A turn before: what the agent offers is known then, and no news of that has the page read the list again below.
  const t = await post("/api/tasks", { project_id: w.project.id, title: "Says how much", prompt: "say made" });
  await post(`/api/tasks/${t.id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${t.id}`); return v.task.state === "idle" && v.turns.length === 1; }, "the first turn to end");
  // Let the first turn's refresh finish before opening Accounts, so no 3 s poll from it is running below.
  // The first read also finishes any startup warm-up that began before the turn ended.
  fs.writeFileSync(clock, "65");
  await get("/api/accounts");
  await waitFor(async () => !(await get("/api/accounts")).accounts.find((a) => a.id === "claude").usage.asking,
    "Claude's refresh after the first turn to finish");
  await w.open("accounts");
  await b.until(`/Weekly limit\\s+40% used/.test(document.querySelector('${ROW}')?.innerText ?? '')`, "the program's own number", 20000);
  ok(!(await b.evaluate(`!!document.querySelector('${SAID}')`)), "before any turn said something, nothing is said of one");

  // From here on whoever reads the list has the program asked: its answer is past its five minutes.
  await b.evaluate(`(() => { window.listReads = 0; const real = window.fetch;
    window.fetch = (path, ...rest) => { if (String(path).startsWith('/api/accounts')) window.listReads++; return real(path, ...rest); }; })()`);
  fs.writeFileSync(clock, "430");
  const before = asked();
  await post(`/api/tasks/${t.id}/prompt`, { text: "planused 0.42 0.634\nwaitfor go\nplanused 0.43 0.99\nwaitfor end" });
  const shows = (words) => b.until(`(document.querySelector('${SAID}')?.innerText ?? '').includes('${words}')`, `the row to say ${words}`, 20000);
  await shows("5-hour limit 42% used, Weekly limit 63% used");
  // The clock is 430 s ahead, so near midnight restEnds adds the day before the time: "12:01 AM" or "Tue, Dec 29 12:01 AM".
  ok(/A task’s turn said at (\d|[A-Z][a-z]{2}, [A-Z][a-z]{2} \d+ \d)/.test(await b.text(SAID)), "while the turn runs, the open page says what it said, and that a turn said it", await b.text(SAID));
  await w.go(t.id);
  await shows("5-hour limit 43% used, Weekly limit 99% used");
  const row = await b.text(ROW), reads = await b.evaluate("window.listReads");
  ok(/Weekly limit\s+40% used/.test(row), "the program's own number stays as it gave it", row);
  ok(reads === 0 && asked() === before, "the page did not read the list for it, and the program was not asked again though its answer is old", `${reads} reads`);

  await b.viewport(390, 844, true);
  const over = await b.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth");
  ok(over <= 0, "on a phone the page is no wider than the screen with it", `${over}px too wide`);
  await w.shot("plan-from-turn-phone.png");

  const { usage } = (await get("/api/accounts")).accounts.find((a) => a.id === "claude");
  ok(usage.quotas.length === 1 && usage.quotas[0].used_percent === 40 && usage.from_turn.quotas.length === 2,
    "in the list the two are apart", JSON.stringify(usage));
} catch (e) { await w.done(e); }
await w.done();
