// seconds: 30
// fits: crates/workroom/web-app/src/task/TaskView.tsx crates/workroom/web-app/src/task/Details.tsx crates/workroom/web-app/src/task/offers.ts
// fits: crates/workroom/web-app/src/task/TaskHead.tsx crates/workroom/web-app/src/task/TaskPanel.tsx crates/workroom/web-app/src/task/useDetails.ts crates/workroom/web-app/src/task/useTaskActions.ts
// What a person does next stands on a task's page with its words at every window size: while the details panel is out of
// sight (a window too narrow for it, a phone, or hidden by the person), Start the agent, Finish, Keep the work, Retry the
// turn or Make it a task is in the task's head, or on a phone on the line under it. Not twice, and not where the page says
// already what comes next: a workflow's bar, a usage limit, a start or a retry whose agent is off.
//   node pages-next-step.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-next-step");
const { b, ok, get, post } = w;
const ended = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return !["new", "working"].includes(v.task.state) && v.turns.at(-1)?.state !== "running" && v; }, `task ${id}'s turn to end`, 60000);
// The next step as a person sees it: its words, or "" where none is in sight or a part of it is off the window or covered.
const next = () => b.evaluate(`(() => {
  const e = document.querySelector("#t-next");
  if (!e || !e.checkVisibility()) return "";
  const r = e.getBoundingClientRect(), at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
  return r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.height >= 28 && e.contains(at) && e.scrollWidth <= e.clientWidth ? e.innerText.trim() : "out of place: " + e.innerText;
})()`);
const fits = () => b.evaluate("document.documentElement.scrollWidth <= innerWidth && document.querySelector('.task-main').scrollWidth <= document.querySelector('.task-main').clientWidth");
const openTask = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.until(`document.querySelector('#t-key')?.dataset.id === '${id}' && !document.querySelector('#task').hidden`, `task ${id}`, 20000); await b.settle(); };

try {
  const folder = `${w.base}/launch`;
  fs.mkdirSync(folder); fs.writeFileSync(`${folder}/brief.md`, "Candles\n");
  const plain = (await post("/api/projects", { path: folder, name: "Launch", keep_history: true })).id;
  const make = async (project_id, title, prompt, start = true) => {
    const { id } = await post("/api/tasks", { project_id, title, prompt });
    if (start) { await post(`/api/tasks/${id}/start`); await ended(id); }
    return id;
  };
  const chat = (await post("/api/chats", { title: "Names for the candles", prompt: "say Fern, Moss, Pine" })).id;
  await ended(chat);
  const LONG = "Write the launch letter to every shop that sold the old candles last winter";
  const steps = [
    ["a task that has not started", await make(plain, LONG, "say hello", false), /^Start the agent$/],
    ["work on a folder of files", await make(plain, LONG, "writenow letter.md Dear shop"), /^Keep the work$/],
    ["work on code", await make(w.project.id, LONG, "writenow a.txt one"), /^Finish: add to main$/],
    ["a turn that failed", await make(plain, LONG, "fail"), /^Retry the turn$/],
    ["a quick chat", chat, /^Make it a task$/],
  ];
  await w.open("overview");
  for (const [width, height, what] of [[950, 800, "beside the side column"], [700, 800, "in a narrow window"], [390, 664, "on a phone"]]) {
    await b.viewport(width, height); await b.settle();
    for (const [of, id, words] of steps) {
      await openTask(id);
      const now = await next();
      ok(words.test(now) && await fits(), `${what} (${width} px) ${of} says its next step, and nothing runs off the side`, `"${now}" ${await fits()}`);
      await w.shot(`next-${width}-${id}.png`);
    }
  }
  // The panel holds the same button: opened, it is not there twice.
  await b.click("#t-panel"); await b.wait("#task.info-open #act-carry", 5000);
  ok(!(await b.evaluate("!!document.querySelector('#t-next')")), "with the details open the next step is in them, not twice");
  await b.key("Escape"); await b.wait("#t-next", 5000);
  await b.click("#t-next"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  ok(/Make a task from this chat/.test(await b.text("#task-dialog-title")), "pressed on a phone, Make it a task opens the form");
  await b.click("#task-cancel");

  // Wide, the details are beside the conversation; a person who hid them still has the next step.
  await b.viewport(1280, 800); await b.settle(); await openTask(steps[1][1]);
  ok(await next() === "" && await b.evaluate("document.querySelector('#act-merge').checkVisibility()"), "on a wide window the details have it, and the head does not");
  await b.click("#t-panel"); await b.wait("#t-next", 5000);
  ok(await next() === "Keep the work", "the details hidden, the head has it", await next());
  await w.shot("next-1280-hidden.png");
  await b.click("#t-next"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  ok(!fs.existsSync(`${folder}/letter.md`), "pressed, Keep the work asks first, as the details' button does");
  await b.key("Escape"); await b.gone("[data-slot=alert-dialog-content]", 5000);

  // Another tab of the panel has not got the button, so the head has it; Changes has it at its top.
  await openTask(steps[1][1]); await b.click("#t-panel"); await b.wait("#act-merge", 5000);
  await b.click("#tabs [data-tab=record]"); await b.wait("#t-next", 5000);
  ok(await next() === "Keep the work", "with the record open beside the conversation, the head has it", await next());
  await b.click("#tabs [data-tab=changes]"); await b.wait("#fin-merge:not([hidden])", 10000);
  ok(await next() === "", "under Changes it is there, and not in the head too", await next());
  await b.click("#tabs [data-tab=session]");

  // Where the task goes on by itself, or the page has said already what comes next, no button invites past that.
  await b.viewport(950, 800); await b.settle();
  await post("/api/orgs/default/workflows", { text: ["schema: 1", "id: letters", "name: Letters", "start: draft", "", "steps:",
    "  - id: draft", "    name: Drafting", "    category: active", "  - id: read", "    name: Reading", "    category: active",
    "  - id: sent", "    name: Sent", "    category: done", ""].join("\n") });
  const item = (await post("/api/tasks", { project_id: plain, title: "A letter on its way", prompt: "writenow other.md Dear shop", workflow: "letters" })).id;
  await post(`/api/tasks/${item}/start`); await ended(item);
  await openTask(item); await b.wait("#t-flow", 10000);
  ok(await next() === "" && await b.evaluate("!document.querySelector('#act-merge').hidden"), "an item between two steps of the person's workflow is not offered Finish over its bar", await next());

  // A long name of a branch is cut short, on the smallest phone too.
  const site = `${w.base}/site`; fs.mkdirSync(site); git(site, "init", "-q", "-b", "release/spring-website-refresh-of-every-page-2026");
  fs.writeFileSync(`${site}/a.txt`, "a\n"); git(site, "add", "-A"); git(site, "commit", "-q", "-m", "a");
  const far = await make((await post("/api/projects", { path: site, name: "Site" })).id, LONG, "writenow b.txt two");
  await b.viewport(320, 640); await openTask(far);
  ok(/^Finish: add to release/.test(await next()) && await fits(), "a long branch name leaves the button inside a small phone", `"${await next()}" ${await fits()}`);
  await w.shot("next-320-long.png");
  await b.viewport(1280, 800); await b.settle(); await openTask(steps[1][1]); await b.click("#t-panel"); await b.wait("#t-next", 5000);

  // While the agent works there is nothing to go on to: a chat's reply is on its way.
  await post(`/api/tasks/${chat}/prompt`, { text: "waitfor go\nsay more names" });
  await openTask(chat);
  await b.until("document.querySelector('#t-state').textContent === 'working'", "the chat to work", 20000).catch(() => {});
  ok(await next() === "", "while the agent works no next step is offered", await next());
  await w.go(chat); await ended(chat); await b.wait("#t-next", 10000);
  ok(await next() === "Make it a task", "it is back once the agent has answered", await next());

  // An agent that was turned off takes no turn, but the work it did can still be kept.
  await b.viewport(950, 800); await b.settle();
  await post("/api/accounts", { id: "off-plan", kind: "claude", label: "Off plan", login_dir: "~/logins/off-plan", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const [made, unstarted] = [await make(plain, "Made before", "writenow fourth.md Dear shop"), (await post("/api/tasks", { project_id: plain, title: "Not begun", prompt: "say hello", kind: "off-plan" })).id];
  await post(`/api/tasks/${made}/runs-as`, { runs_as: "off-plan" });
  await post("/api/accounts/off-plan/offer", { offer: false });
  await openTask(made); await b.wait("#agent-off", 10000);
  ok(await next() === "Keep the work", "work that is done can be kept though its agent was turned off since", await next());
  await openTask(unstarted); await b.wait("#agent-off", 10000);
  ok(await next() === "", "a task whose agent is off is not offered a start it can't make", await next());

  // Last: the limit stops every other turn of the account.
  await b.viewport(950, 800); await b.settle();
  const stopped = await make(plain, "Stopped by a limit", "writenow third.md Dear shop\nlimitalways 3600");
  await openTask(stopped);
  ok(await next() === "" && await b.evaluate("!document.querySelector('#act-merge').hidden"), "work that a usage limit stopped halfway is not offered as finished", await next());
} catch (e) { await w.done(e); }
await w.done();
