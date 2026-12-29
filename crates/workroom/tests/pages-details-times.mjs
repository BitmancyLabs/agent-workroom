// seconds: 25
// fits: crates/workroom/web-app/src/task/TimesCard.tsx crates/workroom/web-app/src/task/Details.tsx crates/workroom/web-app/src/lib/time.ts
// Where a task's time went, in its details: a turn, a check and a wait as the server counts them, read again when one
// ends, and asked for only while the card can be seen. No card for a task that has not begun, for a quick chat, or when
// the answer fails or does not come; nobody is named for a hidden attempt; what is not known is said so.
//   node pages-details-times.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-details-times");
const { b, ok, get, post } = w;
const pid = w.project.id;
const FLOW = `schema: 1
id: timed
name: Build, check, decide
start: build
steps:
  - id: build
    name: Building
    category: active
    on: { enter: [start_agent], turn_end: [use_outcome] }
    outcomes: { done: check }
  - id: check
    name: Checking
    category: active
    on: { enter: [run_check] }
    outcomes: { ok: decide, failed: decide }
  - id: decide
    name: Your decision
    category: waiting
    on: { enter: [wait_for_person] }
    outcomes: { stop: finished }
  - id: finished
    name: Finished
    category: done
`;
const CARD = "#d-times";
const times = (id) => get(`/api/tasks/${id}/times`);
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})?.checkVisibility()`);
const asked = () => b.evaluate("window.__asked");
const says = (re, what) => b.until(`${re}.test(document.querySelector("${CARD}")?.innerText ?? "")`, what, 20000);
// A line of a second at least, so that it has a length to show.
const lasts = (id, what) => waitFor(async () => (await times(id)).lines.some((l) => l.what === what && l.seconds >= 1), `a ${what} of a second`);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.reload(); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.until("!!document.querySelector('#d-runtime')", "the details", 10000); await b.settle(); };
// Shut and opened again, the details ask again; `answer` is what they get: "fail", "hang", an answer, or null for the server's.
const reopen = async (answer) => {
  await b.click("#t-panel"); await b.gone(CARD, 5000);
  const before = await asked();
  await b.evaluate(`window.__answer = ${JSON.stringify(answer)}; 1`);
  await b.click("#t-panel");
  await b.until(`window.__asked > ${before}`, "the card to be asked for", 5000);
};

try {
  await b.onLoad(`{ const real = window.fetch; window.__asked = 0; window.__answer = null;
    window.fetch = (...a) => { if (!/\\/times$/.test(String(a[0]?.url ?? a[0]))) return real(...a);
      window.__asked++; const said = window.__answer;
      if (said === "fail") return Promise.reject(new TypeError("no connection"));
      if (said === "hang") return new Promise((_, no) => a[1].signal.addEventListener("abort", () => { window.__ended = true; no(a[1].signal.reason); }));
      if (said === "hold") return new Promise((yes) => { window.__let = () => yes(real(...a)); });
      return said ? Promise.resolve(new Response(JSON.stringify(said))) : real(...a); }; }`);
  await b.viewport(1440, 1000, false);

  // ------------------------------------------------------------------------------------- nothing has begun, a quick chat
  const idle = await post("/api/tasks", { project_id: pid, title: "Later", prompt: "say later" });
  await open(idle.id);
  ok(!(await has(CARD)) && (await asked()) === 0, "a task that has not begun has no card, and it is not asked for", `${await asked()}`);
  const chat = await post("/api/chats", { prompt: "say Good morning" });
  await waitFor(async () => (await get(`/api/tasks/${chat.id}`)).turns.some((t) => t.state !== "running"), "the chat's turn");
  await open(chat.id);
  ok(!(await has(CARD)) && (await asked()) === 0, "nor has a quick chat", `${await asked()}`);

  // --------------------------------------------------------------------------------------- a turn, a check and a wait
  await post("/api/orgs/default/workflows", { text: FLOW });
  await post(`/api/projects/${pid}/check-command`, { command: w.GATE });
  const { id } = await post("/api/tasks", { project_id: pid, title: "Print the programme", prompt: "waitfor go\nwritenow page.txt draft\noutcome done", mode: "accept-edits", workflow: "timed" });
  await lasts(id, "turn");
  await w.go(id);
  await w.atGate(id); await lasts(id, "check");
  await open(id);
  await says(/a turn by .+ in the step Building/, "the turn in the card");
  ok(/as of \d/.test(await b.text("#d-times-as-of")) && (await asked()) === 1, "while the task is open the card says as of when it is, and it was asked for once", await b.text(CARD));
  await w.openGate(id);
  await b.until("window.__asked === 2", "the card to be read again once the check ended", 20000);
  ok(await has(CARD), "the end of the check has it read again");
  // The wait goes on, and what else took long is over: once it is the longest, it stays that.
  await waitFor(async () => { const { lines } = await times(id), last = lines.at(-1); return last.for === "choice" && lines.every((l) => l === last || l.seconds < last.seconds); }, "the wait to be the longest");
  await reopen(null);
  await says(/waited for a person's choice in its workflow/, "the wait among what took longest");
  const card = await b.text(CARD), { sums } = await times(id);
  ok(/Agents worked\s+\d+s, \d+s of it waiting for tools/.test(card) && /Checks ran\s+\d+s while no agent worked/.test(card) && /Waited\s+\d+s \(most of it: \d+s /.test(card) && /In all\s+\d+/.test(card),
    "the card has the command's four sums", card);
  ok(card.match(/Agents worked\s+(\d+)s/)[1] === String(sums.agents_seconds) && card.match(/Checks ran\s+(\d+)s/)[1] === String(sums.checks_seconds), "with the server's numbers", `${card} ${JSON.stringify(sums)}`);
  ok(/^\d+s waited for a person's choice/.test(await b.text("#d-times-longest")) && (await b.evaluate("document.querySelectorAll('#d-times-longest li').length")) === 3, "and below them the three longest", await b.text("#d-times-longest"));
  ok(/Runtime counts whole turns, also while one waited for an answer; “Agents worked” does not\./.test(card), "it says how Runtime differs", card);

  // ------------------------------------------------------------------------- nothing moves when it comes, or is read again
  await reopen("hold");
  await b.evaluate("document.querySelector('#d-dev').scrollIntoView({ block: 'center' }); 1"); await b.settle();
  const places = () => b.evaluate(`JSON.stringify([...document.querySelectorAll(".d-body > :not(${CARD})")].map((e) => [e.id, e.getBoundingClientRect().top]))`);
  const held = await places();
  ok(!(await has(CARD)) && /d-wall|d-dev/.test(held), "the answer is held back, and the rest of the details stands", held);
  await b.evaluate("window.__let(); 1"); await b.wait(CARD, 10000); await b.settle();
  ok((await places()) === held, "nothing in the details moves when the card comes", `${held} ${await places()}`);
  ok(await b.evaluate(`!document.querySelector("${CARD}").nextElementSibling`), "and nothing stands below it, to move when it is read again");
  await b.evaluate("window.__answer = null; 1");

  // --------------------------------------------------------------------------------------------- only while it is seen
  const before = await asked();
  await b.click("[data-tab=changes]"); await b.gone(CARD, 5000);
  ok((await asked()) === before, "behind the Changes there is no card");
  await b.click("[data-tab=session]"); await b.wait(CARD, 10000);
  await w.shot("details-times-wide.png");
  await b.viewport(390, 844, true); await open(id);
  ok(!(await has(CARD)) && (await asked()) === 0, "on a phone it is not asked for before the details are opened", `${await asked()}`);
  await b.click("#t-panel"); await b.wait(CARD, 10000);
  ok((await b.evaluate("document.querySelectorAll('#d-times dt').length")) === 4 && await w.fits()
    && await b.evaluate("(() => { const c = document.querySelector('#d-times'); return c.scrollWidth <= c.clientWidth + 1; })()"), "opened, it has the same rows, and nothing runs off");
  await b.evaluate("document.querySelector('#d-times').scrollIntoView(); 1"); await b.settle();
  await w.shot("details-times-phone.png");
  await b.evaluate(`location.hash = "task-${id}?beside=side/${id}"; 1`);
  await b.gone(CARD, 5000);
  ok(true, "under a page that lies over the task there is no card");
  await b.evaluate(`location.hash = "task-${id}"; 1`);
  await b.wait(CARD, 10000);
  await b.viewport(1440, 1000, false); await open(id); await b.wait(CARD, 10000);

  // ------------------------------------------------------------------------------------------- no answer, and what is not known
  await reopen("hang");
  ok(!(await has(CARD)), "while no answer comes there is no card");
  await reopen(null); await b.wait(CARD, 10000);
  ok(await b.evaluate("window.__ended === true"), "that question is given up with the details, and the next opening asks again");
  await reopen("fail");
  await b.until(`window.__asked >= 2`, "the second try", 10000); await b.settle();
  ok(!(await has(CARD)) && !/no connection/.test(await b.text("#app")) && /Runtime/.test(await b.text("#d-facts")), "a request that fails leaves no card and no error, and the rest stands");
  const turn = (seconds, more) => ({ what: "turn", turn: 7, agent: "Ada", step: "build", seconds, tools_seconds: null, ...more });
  const all = { agents_seconds: 2165, tools_seconds: 1623, turns_tools_not_known: 2, checks_seconds: 0, checks_beside_seconds: 65, waited_seconds: 45_700, waited_for: [{ for: "finish", seconds: 45_000 }, { for: null, seconds: 400 }, { for: "moonrise", seconds: 300 }], all_seconds: 3 * 86400 };
  const lines = [turn(2000, { tools_seconds: 1623 }), { what: "wait", for: "answer", seconds: 9 }, turn(165), { what: "wait", for: null, seconds: 30_000 }, { what: "wait", for: "moonrise", seconds: 20_000 }, { what: "wait", for: "finish", seconds: 45_000 }];
  await reopen({ to: 1_800_000_000, ended: true, lines, sums: all });
  await b.wait(CARD, 10000);
  const told = (await b.text(CARD)).replace(/\s+/g, " ");
  ok(told.includes("36m 05s, 27m 03s of it waiting for tools, and 2 turns not known") && told.includes("0s while no agent worked, 1m 05s beside a turn") && told.includes("12h 41m (most of it: 12h 30m its Finish, 6m 40s not known, 5m 00s not known)") && told.includes("In all 3 days"),
    "long times are in hours and days, and a reason that is not known, or that the page has no words for, is said as not known", told);
  ok(told.includes("What took longest 12h 30m waited for its Finish 33m 20s part of a turn by Ada in the step Building, 27m 03s of it waiting for tools 2m 45s part of a turn by Ada in the step Building Runtime"),
    "a wait with no known reason is not among the longest, and a turn in two lines is said in parts", told);
  ok(!(await has("#d-times-as-of")), "a task that ended has no time as of when");
  await reopen({ to: 1, ended: true, lines: [...lines.slice(2, 3), { what: "check", check: 3, quick: false, seconds: 50 }, { what: "check", check: 3, quick: true, seconds: 40 }], sums: { ...all, tools_seconds: null } });
  await says(/36m 05s; how much of it waiting for tools is not known/, "that the tools are not known");
  ok(!/0s of it/.test(await b.text(CARD)), "tools nobody counted are not told as 0", await b.text(CARD));
  ok(/50s the project's check\s+40s the quick check/.test(await b.text("#d-times-longest")), "a check is said by which of the two it is", await b.text("#d-times-longest"));

  // ------------------------------------------------------------------------------------------------- a hidden attempt
  const work = await post(`/api/projects/${pid}/tries`, { title: "Name the shop", prompt: "waitfor go\nsay Quince", hide: true, attempts: [{ kind: "claude", model: "haiku" }, { kind: "claude", model: "opus" }] });
  await post(`/api/projects/${pid}/tries/${work.id}/start`);
  const one = work.attempts[0].task;
  await lasts(one, "turn");
  ok((await times(one)).hidden === true, "the server hides who did the attempt");
  await b.goto(`${w.url}#task-${one}`); await b.reload(); await b.click("#t-hidden-open", 20000);
  await says(/What took longest/, "the card of the attempt");
  ok(/a turn/.test(await b.text("#d-times-longest")) && !/ by |Claude|Haiku|Opus/i.test(await b.text(CARD)), "its card names nobody", await b.text(CARD));
  for (const a of work.attempts) await w.go(a.task);
  await w.done();
} catch (e) { await w.done(e); }
