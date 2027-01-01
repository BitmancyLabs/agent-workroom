// seconds: 35
// fits: crates/workroom/web-app/src/views/NewTask.tsx crates/workroom/web-app/src/lib/newTaskRuns.ts crates/workroom/web-app/src/pages/AgentPanel.tsx crates/workroom/web-app/src/pages/Agents.tsx crates/workroom/src/engine/chats.rs
// A quick chat is held with one of the person's own named agents (a copywriter), not only with an agent program: from the
// agent's own page, or picked in the form. It is told that agent's instructions and answers by its name; made into a task,
// the task is that agent's too.
//   node pages-chat-agent.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// A second agent program, for one project to run: one that says its version, and nothing more.
const bin = fs.mkdtempSync(`${os.tmpdir()}/chat-agent-`);
process.on("exit", () => fs.rmSync(bin, { recursive: true, force: true }));
fs.writeFileSync(`${bin}/copilot`, "#!/bin/sh\necho 0.0.1\n", { mode: 0o755 });
const w = await startWorkroom("pages-chat-agent", { env: { PATH: `${bin}:${process.env.PATH}` } });
const { b, ok, get, post } = w;
const answered = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return !["new", "working"].includes(v.task.state) && v.turns.at(-1)?.state !== "running" && v; }, `chat ${id}'s answer`, 60000);
const value = (sel) => b.evaluate(`document.querySelector(${JSON.stringify(sel)})?.dataset.value`);
const opened = async () => { await b.until("/^#task-\\d+$/.test(location.hash) && document.querySelector('#task-dialog').hidden", "the chat's page", 20000); return Number((await b.evaluate("location.hash")).slice(6)); };

try {
  const folder = `${w.base}/spring`;
  fs.mkdirSync(folder); fs.writeFileSync(`${folder}/brief.md`, "Candles\n");
  const shop = (await post("/api/projects", { path: folder, name: "Spring shop", keep_history: true })).id;
  await post("/api/orgs/default/agents", { name: "Copywriter", about: "Writes the words of the shop", kind: "claude", model: "opus", mode: "ask", instructions: "Write short, warm sentences." });
  await post("/api/orgs/default/agents", { name: "Planner", kind: "claude", mode: "plan", instructions: "Plan first." });

  await w.open("agents");
  await b.click('[data-agent="copywriter"] .ag-open'); await b.wait("#ag-form .ag-chat:not([disabled])", 10000);
  await w.shot("chat-agent-page.png");
  await b.click("#ag-form .ag-chat"); await b.wait("#task-dialog:not([hidden])", 10000);
  await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the form to take the agent", 10000);
  ok(await b.text("#task-dialog-title") === "New quick chat" && await value("#task-model") === "opus" && /Copywriter's instructions/.test(await b.text("#task-named-note")),
    "Chat on an agent's page opens a quick chat with that agent, its model chosen, and says its instructions go along", await b.text("#task-form"));
  await w.shot("chat-agent-form.png");
  await b.type("#task-prompt", "say Warm light, slow evenings."); await b.click("#task-create");
  const chat = await opened();
  const v = await answered(chat);
  ok(v.chat && v.task.named_agent === "copywriter" && v.task.agent_notes === "Write short, warm sentences." && v.task.model === "opus", "the chat is held as that agent, with its instructions", JSON.stringify([v.task.named_agent, v.task.agent_notes, v.task.model]));
  const says = "[...document.querySelectorAll('#stream .msg.agent')].map((m) => m.innerText).join('\\n')";
  await b.until(`/Warm light/.test(${says})`, "the answer", 10000);
  ok(/^Copywriter/m.test(await b.evaluate(says)), "and it answers by its name", await b.evaluate(says));

  // What the person had in the New task form is there again after they looked at the chat's form and closed it.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 10000);
  await b.type("#task-prompt", "my own draft"); await w.pick("#task-model", "Haiku"); const own = await value("#task-model");
  await b.click("#task-cancel");
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await w.pick("#task-project", "Spring shop"); await b.until("document.querySelector('#task-model').dataset.value === 'opus'", "the agent's model", 10000);
  await b.click("#task-cancel"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 10000);
  ok(await b.evaluate("document.querySelector('#task-prompt').value") === "my own draft" && await value("#task-model") === own && !(await value("#task-named")), "a chat's form that was closed leaves the person's own draft, model and agent as they were", JSON.stringify([own, await value("#task-model"), await value("#task-named")]));
  // In the plain form too: what an agent brought goes with it, and what the person chose after it stays.
  await w.pick("#task-named", "Copywriter"); await b.click("#task-cancel"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 10000);
  const plain = await value("#task-model");
  await w.pick("#task-named", "Copywriter"); await w.pick("#task-model", "Sonnet"); const chose = await value("#task-model");
  await b.click("#task-cancel"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 10000);
  ok(plain === own && chose !== own && await value("#task-model") === chose, "a named agent's model does not stay for the next task, one the person chose does", JSON.stringify([plain, chose, await value("#task-model")]));
  await w.pick("#task-model", "Haiku");
  await b.type("#task-prompt", ""); await b.click("#task-cancel");

  // Made into a task: the same agent does it.
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await w.pick("#task-model", "Haiku");
  await w.pick("#task-project", "Spring shop");
  await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the form to take the chat's agent", 10000);
  ok(await value("#task-model") === own, "made into a task, the chat's agent is chosen for it, and a model the person picked before stays", await value("#task-model"));
  await b.type("#task-prompt", "say carried on"); await b.click("#task-create");
  const task = await opened();
  const made = (await get(`/api/tasks/${task}`)).task;
  ok(made.named_agent === "copywriter" && made.project_id === shop, "and the task is that agent's", JSON.stringify([made.named_agent, made.project_id]));

  // The side's Chat button: nobody is chosen, and the menu has them. One that plans first plans nothing in a chat.
  await b.click("#chat-new"); await b.wait("#task-dialog:not([hidden]) #task-named", 10000);
  ok(await value("#task-named") === "", "Chat at the side chooses none of them by itself", await value("#task-named"));
  await w.pick("#task-named", "Planner");
  await b.type("#task-prompt", "say Two plans."); await b.click("#task-create");
  const second = await answered(await opened());
  ok(second.task.named_agent === "planner" && second.task.mode !== "plan", "one picked there holds the chat", JSON.stringify([second.task.named_agent, second.task.mode]));

  // It may edit without asking now: that is its own, and is not left behind for another project's agent.
  await post("/api/orgs/default/agents/copywriter", { name: "Copywriter", about: "Writes the words of the shop", kind: "claude", model: "opus", mode: "accept-edits", instructions: "Write short, warm sentences." });
  // One project runs another program and no other: the chat's agent comes and goes with the project, one picked by hand stays.
  await post(`/api/projects/${w.project.id}/settings`, { key: "agent.kind", value: "copilot" });
  await b.goto(`${w.url}#task-${chat}`); await b.reload(); await b.until(`document.querySelector('#t-key')?.dataset.id === '${chat}'`, "the chat again", 20000);
  await b.click("#act-carry", 20000); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await w.pick("#task-project", w.project.name); await b.wait("#task-named", 10000); await b.settle();
  const seen = [await value("#task-named"), await b.text("#task-kind")];
  await w.pick("#task-project", "Spring shop"); await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the agent where it can run", 10000);
  const may = await value("#task-mode");
  await w.pick("#task-project", w.project.name); await b.settle(); seen.push(await value("#task-named"));
  const left = [await value("#task-mode"), await value("#task-model")];
  ok(may === "accept-edits" && left[0] === "ask" && left[1] !== "opus", "its leave to edit without asking and its model go with it", JSON.stringify([may, left]));
  await w.pick("#task-project", "Spring shop"); await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the agent again", 10000);
  ok(!seen[0] && /Copilot/.test(seen[1]) && !seen[2], "a project that can't run the chat's agent gets the one it offers, and the agent is back in one that can", JSON.stringify(seen));
  await w.pick("#task-named", "None"); await b.settle();
  ok(await value("#task-mode") === "ask", "nor does it stay when the person takes the agent out", await value("#task-mode"));
  await w.pick("#task-named", "Copywriter"); await b.settle();
  ok(await value("#task-mode") === "accept-edits", "it is there with the agent", await value("#task-mode"));
  await w.pick("#task-mode", "Ask me each time"); await w.pick("#task-project", w.project.name); await b.settle(); await w.pick("#task-project", "Spring shop"); await b.until("document.querySelector('#task-named')?.dataset.value === 'copywriter'", "the agent once more", 10000);
  ok(await value("#task-mode") === "ask", "and what the person chose for file edits stays theirs", await value("#task-mode"));
  await w.pick("#task-project", w.project.name); await w.pick("#task-named", "Planner"); await w.pick("#task-project", "Spring shop"); await b.settle();
  ok(await value("#task-named") === "planner", "an agent the person picked instead is not replaced by the chat's", await value("#task-named"));
  await b.click("#task-cancel");
  await post(`/api/projects/${w.project.id}/settings`, { key: "agent.kind", unset: true });

  // An agent that is not there any more is not chosen: the task then takes the program the chat ran as.
  ok((await get(`/api/tasks/${chat}/carry`)).agent === "copywriter", "the chat says whose it was");
  await post("/api/orgs/default/agents/copywriter/remove", {});
  ok((await get(`/api/tasks/${chat}/carry`)).agent === null, "an agent that was removed since is not chosen for the task");

  // An agent on an account of its own: the task runs as that, until the chat is moved to another.
  const server = http.createServer((req, res) => {
    req.resume();
    req.on("end", () => {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify(req.url === "/v1/models" ? { object: "list", data: [{ id: "small" }] }
        : { id: "msg", type: "message", role: "assistant", model: "small", content: [{ type: "text", text: "pong" }], stop_reason: "end_turn", stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 } }));
    });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r)); server.unref();
  await post("/api/accounts", { id: "small-one", kind: "claude", label: "Small model here", base_url: `http://127.0.0.1:${server.address().port}`, model: "small", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await post("/api/orgs/default/agents", { name: "Namer", kind: "claude", account: "small-one", instructions: "Name things." });
  const names = (await post("/api/chats", { agent: "namer", prompt: "say Fern" })).id;
  await answered(names);
  await b.goto(`${w.url}#task-${names}`); await b.reload(); await b.until(`document.querySelector('#t-key')?.dataset.id === '${names}'`, "the namer's chat", 20000);
  await b.click("#act-carry", 20000); await b.wait("#task-dialog:not([hidden]) #task-prompt", 15000);
  await w.pick("#task-project", "Spring shop"); await b.until("document.querySelector('#task-named')?.dataset.value === 'namer'", "the agent where it can run", 10000);
  ok(/Small model/.test(await b.text("#task-kind")), "an agent on another account brings it to the task's form", await b.text("#task-kind"));
  await b.click("#task-cancel");
  await post(`/api/tasks/${names}/runs-as`, { runs_as: "claude" });
  ok((await get(`/api/tasks/${names}/carry`)).agent === null, "a chat moved to another account is not that agent's any more");

  // Another organization's quick chats offer its own agents.
  const org = (await post("/api/orgs", { name: "Candle shop" })).org?.id ?? "candle-shop";
  await post(`/api/orgs/${org}/agents`, { name: "Bookkeeper", kind: "claude", instructions: "Count." });
  await b.evaluate(`localStorage.setItem("workroom.org", ${JSON.stringify(org)})`); await b.reload(); await w.open("overview");
  await b.click("#chat-new"); await b.wait("#task-dialog:not([hidden]) #task-named", 10000);
  await w.pick("#task-named", "Bookkeeper"); await b.type("#task-prompt", "say Counted."); await b.click("#task-create");
  const theirs = (await answered(await opened())).task;
  ok(theirs.org === org && theirs.named_agent === "bookkeeper", "in another organization a chat is held with that one's agent", JSON.stringify([theirs.org, theirs.named_agent]));
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");

  await b.viewport(390, 664); await b.goto(`${w.url}#agents`); await b.reload();
  await b.click('[data-agent="planner"] .ag-open', 20000); await b.wait("#ag-form .ag-chat", 10000); await b.settle();
  ok(await b.evaluate("(() => { const r = document.querySelector('#ag-form .ag-chat').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && document.documentElement.scrollWidth <= innerWidth; })()"), "on a phone the button is on the agent's page whole");
  await w.shot("chat-agent-phone.png");
} catch (e) { await w.done(e); }
await w.done();
