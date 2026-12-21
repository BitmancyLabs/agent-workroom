// Switching a task to another agent or account, as a person does it: the Agent menu in the reply box, on every task,
// and the offer above the box when the account a task runs as is used up. The agent's menu lists each model once.
//   node pages-switch-agent.mjs WORKROOM [PICTURE-FOLDER]
import path from "node:path";
import { startWorkroom, waitFor, FITS } from "./kitpage.mjs";

const w = await startWorkroom("pages-switch-agent", { env: { WORKROOM_AGENT_KIND: "copilot", WORKROOM_AGENT_ARGS: "--acp --lists-twice",
  WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_acp.py") } });
const { b, ok, get, post } = w;
const pid = w.project.id;
const ended = (id, n) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === n && v; }, `turn ${n} of the task to end`, 60000);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.wait("#cm-agent", 20000); };
const menu = () => b.text("[data-menu=agent]");

try {
  // One agent offered: the menu is there all the same, and says where more come from.
  const id = (await post("/api/tasks", { project_id: pid, title: "Spent", prompt: "spent Error: You have exceeded your monthly quota\nsay the first ask", mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await ended(id, 1);
  await open(id);
  await b.wait("#account-stop", 20000);
  ok(/No other agent is offered here/.test(await b.text("#account-stop")), "with no other agent, the task says where to add one", await b.text("#account-stop"));
  ok(/GitHub Copilot CLI/.test(await b.text("#cm-agent")), "the reply box names the agent beside the model", await b.text("#cm-agent"));
  await b.click("#cm-agent");
  await b.wait("[data-menu=agent] [data-accounts]", 5000);
  ok(/only agent offered here/.test(await menu()), "its menu says it is the only one", await menu());
  await b.click("[data-menu=agent] [data-accounts]");
  await b.wait("#account-list", 10000);
  ok(true, "and leads to Accounts, where another is added");

  await post("/api/accounts", { id: "second", kind: "copilot", label: "Second plan", login_dir: "~/logins/second" });
  await post("/api/accounts/second/offer", { offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  // The model menu lists "Fast" once, though the agent said it twice.
  await open(id);
  await b.reload();
  await b.wait("#account-stop-move", 20000);
  await b.click("#cm-model");
  await b.wait("[data-menu=model] [data-model]", 5000);
  const models = await b.evaluate("[...document.querySelectorAll('[data-menu=model] [data-model]')].map((e) => e.dataset.model).join()");
  ok(models === ",fast,smart", "a model the agent lists twice is in the menu once", models);
  await w.shot("switch-agent-model-menu.png");
  await b.click("[data-menu=model] [data-other-agent]");
  await b.wait("[data-menu=agent] [data-agent=second]", 5000);
  ok(!(await b.evaluate("!!document.querySelector('[data-menu=model]')")), "and it leads to the agents this task can run as");
  await b.click("#cm-agent");
  await b.gone("[data-menu=agent]", 5000);

  // The offer, at the sizes the page is used at.
  const said = await b.text("#account-stop");
  ok(/^GitHub Copilot CLI has reached its usage limit, so this task stopped\.[\s\S]*Run this task as[\s\S]*Second plan[\s\S]*Switch and go on/.test(said),
    "a task whose account is used up says so above its box, with the switch there", said);
  for (const [width, height, name] of [[1440, 900, "wide"], [950, 865, "half"], [710, 865, "narrow"], [390, 844, "phone"]]) {
    await b.viewport(width, height, width < 500);
    await b.wait("#cm-agent", 10000);
    const at = await b.evaluate(`(() => { const r = (s) => document.querySelector(s).getBoundingClientRect(); const box = r("#composer"), a = r("#cm-agent"), m = r("#cm-model"), mv = r("#account-stop-move");
      return { fits: ${FITS}, agent: a.width >= 28 && a.left >= box.left && a.right <= box.right, model: m.width >= 28 && m.right <= box.right, row: Math.abs(a.top - m.top) < 4, move: mv.width > 60 && mv.right <= innerWidth }; })()`);
    ok(at.fits && at.agent && at.model && at.row && at.move, `the Agent menu and the switch are whole at ${width} px`, JSON.stringify(at));
    await w.shot(`switch-agent-${name}.png`);
    await b.click("#cm-agent");
    await b.wait("[data-menu=agent] [data-agent]", 5000);
    const inside = await b.evaluate("(() => { const r = document.querySelector('[data-menu=agent]').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.top >= 0; })()");
    ok(inside && /GitHub Copilot CLI[\s\S]*Second plan/.test(await menu()), `and its menu is in the window, with the agents to choose, at ${width} px`, await menu());
    await w.shot(`switch-agent-menu-${name}.png`);
    await b.click("#cm-agent");
    await b.gone("[data-menu=agent]", 5000);
  }
  await b.viewport(0, 0);

  // Switched there, it goes on at once with what was asked.
  await b.click("#account-stop-move");
  const v = await ended(id, 2);
  ok(v.task.kind === "second" && v.turns[1].state === "done", "pressed, the task goes on as the other account at once", JSON.stringify([v.task.kind, v.turns[1].state]));
  await b.until("!document.querySelector('#account-stop')", "the offer to go", 10000);
  const stream = await waitFor(async () => { const t = await b.evaluate("document.querySelector('#stream').textContent"); return /turn 1 of this conversation[\s\S]*You moved this task|You moved this task[\s\S]*turn 1 of this conversation/.test(t) && t; }, "the conversation to go on", 10000)
    .catch(() => b.evaluate("document.querySelector('#stream').textContent"));
  ok(/You moved this task to Second plan\. It goes on there now/.test(stream) && /turn 1 of this conversation/.test(stream), "the conversation says so, and the new agent answers in one of its own", stream.slice(-900));
  ok(/Second plan/.test(await b.text("#cm-agent")), "and the reply box names the new one", await b.text("#cm-agent"));

  // Any time, from the menu: asked first, and nothing runs until the person writes.
  await b.click("#cm-agent");
  await b.wait("[data-menu=agent] [data-agent=copilot]", 5000);
  await b.click("[data-menu=agent] [data-agent=copilot]");
  await b.wait("[data-slot=alert-dialog-content]", 5000);
  const ask = await b.text("[data-slot=alert-dialog-content]");
  ok(/Switch this task to GitHub Copilot CLI\?/.test(ask) && /work done so far stays/.test(ask) && /starts at your next message/.test(ask), "a switch says first what is kept and what is not", ask);
  await w.shot("switch-agent-ask.png");
  await w.answer("Cancel");
  ok((await get(`/api/tasks/${id}`)).task.kind === "second", "cancelled, nothing changes");
  await b.click("#cm-agent");
  await b.wait("[data-menu=agent] [data-agent=copilot]", 5000);
  await b.click("[data-menu=agent] [data-agent=copilot]");
  await w.answer("Switch");
  await b.until("/GitHub Copilot CLI/.test(document.querySelector('#cm-agent').innerText)", "the box to name the agent chosen", 10000);
  const after = await get(`/api/tasks/${id}`);
  ok(after.task.kind === "" && after.turns.length === 2, "chosen, the task runs as it from the next message", JSON.stringify([after.task.kind, after.turns.length]));
} catch (e) { ok(false, "the page checks ran to their end", e.stack ?? String(e)); }
await w.done();
