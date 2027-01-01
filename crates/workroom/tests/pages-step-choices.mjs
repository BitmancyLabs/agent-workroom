// seconds: 10
// fits: crates/workroom/web-app/src/task/chatView.ts crates/workroom/web-app/src/chat/Composer.tsx crates/workroom/web-app/src/chat/boxTypes.ts crates/workroom/web-app/src/chat/replyRules.ts crates/workroom/web-app/src/chat/attached.ts crates/workroom/web-app/src/chat/useUnsent.ts crates/workroom/web-app/src/chat/ReplyLists.tsx crates/workroom/web-app/src/chat/ReplyMenus.tsx crates/workroom/src/engine/composer/choices.rs crates/workroom/src/engine/who_runs.rs crates/workroom/src/engine/actions/agents.rs
// The model and the mode of an item on a workflow where a step has an agent of its own: the buttons under the box say what
// the next message meets, the menus choose for the item's own agent and say so, and what is chosen is still there when
// that agent takes over again.
//   node pages-step-choices.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-step-choices");
const { b, ok, get, post } = w;
const TEXT = `schema: 1
id: handed
name: Handed over
start: work

steps:
  - id: work
    name: Being read
    category: active
    agent: reader
  - id: own
    name: Your own agent
    category: active
  - id: finished
    name: Finished
    category: done
`;
const item = (id) => get(`/api/tasks/${id}`);
const ended = (id, n) => waitFor(async () => { const v = await item(id); return v.task.state === "idle" && !v.workflow?.busy && v.turns.length === n && v; }, `turn ${n} to end`, 60000);
const words = (at) => b.text(at);
const pick = async (menu, at) => {
  await b.click(`#cm-${menu}`);
  await b.wait(`[data-menu=${menu}] ${at}`, 10000);
  const said = await words(`[data-menu=${menu}]`);
  await b.click(`[data-menu=${menu}] ${at}`);
  await b.gone(`[data-menu=${menu}]`, 5000);
  return said;
};

try {
  await post("/api/orgs/default/agents", { name: "Reader", kind: "claude", instructions: "Read it." });
  await post("/api/orgs/default/workflows", { text: TEXT });
  const id = (await post("/api/tasks", { project_id: w.project.id, title: "Two agents", prompt: "heard", workflow: "handed", mode: "ask" })).id;
  await post(`/api/tasks/${id}/start`);
  await ended(id, 1);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#cm-model", 20000);
  await b.until("/Reply to Reader/.test(document.querySelector('#composer')?.outerHTML ?? '')", "the box to name the step's agent", 10000);
  const mode = await words("#cm-mode");
  ok(/Asks/.test(mode) && /Reader works with in this step/.test(await b.evaluate("document.querySelector('#cm-mode').title")), "the mode button is the step's agent's, and says so", mode);

  // Freer, for the item: its own agent has it, and the step's agent, whose page names no mode, does not.
  const menu = await pick("mode", "[data-mode=accept-edits]");
  ok(/How the item's own agent works/.test(menu), "the menu says whom it is for", menu);
  await b.until("/never works more freely than this/.test(document.querySelector('#stream').textContent)", "the conversation to say whom the mode is for", 10000);
  ok(/Asks/.test(await words("#cm-mode")), "and the button still says what the next message meets", await words("#cm-mode"));
  const models = await pick("model", "[data-model=opus]");
  ok(/This is for the item's own agent\. Reader keeps the model its own page names/.test(models), "the model's menu says whom it is for", models);
  await b.until("/Reader keeps the model and thinking level/.test(document.querySelector('#stream').textContent)", "the conversation to say whom the model is for", 10000);
  await w.shot("step-choices.png");
  await post(`/api/tasks/${id}/prompt`, { text: "heard" });
  const again = await ended(id, 2);
  ok(again.task.mode === "ask" && again.task.model === "", "the step's agent works as its own page says", JSON.stringify([again.task.mode, again.task.model]));

  // The item leaves the step: its own agent takes the next message, with what was chosen.
  await post(`/api/tasks/${id}/move`, { step: "own" });
  await b.until("/Reply to Claude Code/.test(document.querySelector('#composer')?.outerHTML ?? '')", "the box to name the item's own agent", 10000);
  const said = [await words("#cm-mode"), await words("#cm-model")];
  ok(/Edits go ahead/.test(said[0]) && /Opus/.test(said[1]), "the buttons say what was chosen for it", JSON.stringify(said));
  ok(/opus \(Reader: agent's default\)/.test(await words("#d-model")), "the details name both models", await words("#d-model"));
  await post(`/api/tasks/${id}/prompt`, { text: "heard" });
  const own = await ended(id, 3);
  ok(own.task.mode === "accept-edits" && own.task.model === "opus" && !own.task.agent_on, "and it runs with that", JSON.stringify([own.task.mode, own.task.model, own.task.agent_on]));

  await b.viewport(390, 844, true);
  await b.wait("#cm-mode", 10000);
  await b.click("#cm-model");
  await b.wait("[data-menu=model] [data-model]", 5000);
  ok(await b.evaluate(FITS), "and nothing is wider than a phone");
} catch (e) { ok(false, "the page checks ran to their end", e.stack ?? String(e)); }
await w.done();
