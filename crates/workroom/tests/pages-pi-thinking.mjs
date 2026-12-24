// How much the model of a person's own server thinks, chosen in the reply box of a task that Pi runs: the levels the
// server takes, by names a person understands, and one line in their place where there is nothing to choose.
//   node pages-pi-thinking.mjs WORKROOM [PICTURE-FOLDER]
// fits: crates/workroom/src/engine/pi_thinking.rs crates/workroom/web-app/src/task/chatView.ts
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// A stand-in for vLLM: it gives a prompt's tokens, and keeps what each chat was sent. `template` says what its model's
// chat template makes of the two words; it knows on and off at first.
const onAndOff = (k) => (k.enable_thinking === false ? "off" : "on");
let template = onAndOff;
const chats = [];
const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (d) => (body += d));
  req.on("end", () => {
    const kwargs = (body ? JSON.parse(body) : {}).chat_template_kwargs ?? {};
    const answers = {
      "/v1/models": () => ({ data: [{ id: "qwen-4", max_model_len: 65536 }] }),
      "/tokenize": () => ({ count: 2, tokens: [...Buffer.from(template(kwargs))] }),
      "/v1/chat/completions": () => { chats.push(kwargs); return { choices: [{ message: { role: "assistant", content: "pong" }, finish_reason: "stop" }] }; },
    };
    const said = answers[req.url]?.();
    res.writeHead(said ? 200 : 404, { "content-type": "application/json" }); res.end(JSON.stringify(said ?? {}));
  });
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));

// Pi and its adapter as npm installs them, in a home folder of the test's own.
const w = await startWorkroom("pages-pi-thinking", { env: (base) => {
  const me = `${base}/home`;
  const lay = "import pathlib, sys; sys.path.insert(0, sys.argv[2]); import flow_pi_flow as f; me = pathlib.Path(sys.argv[3]); print(f.stand_in_pi(me)[1]); f.stand_in_newer_pi(me)";
  const path = execFileSync("python3", ["-c", lay, process.argv[2], import.meta.dirname, me]).toString().trim();
  fs.writeFileSync(`${me}/npm/lib/node_modules/pi-acp/package.json`, '{"name": "pi-acp", "version": "0.0.36"}');
  return { HOME: me, PATH: `${path}:${process.env.PATH}` };
} });
const { b, ok, get, post } = w;

let error;
try {
  await post("/api/accounts", { id: "pi-here", kind: "pi", label: "Pi here", base_url: `http://127.0.0.1:${server.address().port}`, model: "qwen-4" });
  await post("/api/settings", { key: "agent.kinds", value: "pi-here" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await waitFor(async () => (await get("/api/state")).agent_reports?.["pi-here"]?.efforts?.length, "the account's levels");
  const t = (await post("/api/tasks", { project_id: w.project.id, title: "Thinks", prompt: "piask", kind: "pi-here" })).id;
  await post(`/api/tasks/${t}/start`);
  const rested = async (turns) => { const v = await get(`/api/tasks/${t}`); return v.turns.length === turns && v.task.state !== "working" && v; };
  await waitFor(() => rested(1), "the first turn");
  await b.goto(`${w.url}#task-${t}`); await b.wait("#cm-effort", 20000); await b.settle();

  const menu = async () => { await b.tap("#cm-effort"); await b.wait("#cm-menu[data-menu=effort]", 5000); return b.text("#cm-menu"); };
  const listed = await menu();
  ok(/\bOff\b/.test(listed) && /\bOn\b/.test(listed) && !/medium|minimal|high/i.test(listed), "a model that knows on and off alone offers those two, by those names", listed);
  await w.shot("pi-thinking-on-off.png");
  await b.click("#cm-menu [data-effort=off]");
  await b.until("/Thinking: Off/.test(document.querySelector('#cm-effort').textContent)", "the level to be chosen");
  await b.until("/You set thinking to off/.test(document.querySelector('#stream').textContent)", "the choice in the conversation");
  const send = async (turns) => {
    await b.write("#followup [contenteditable]", "piask"); await b.click("#followup-send");
    await waitFor(() => rested(turns), `turn ${turns}`);
  };
  await send(2);
  ok(JSON.stringify(chats.at(-1)) === '{"enable_thinking":false}', "what a person chose there is what the server is sent", JSON.stringify(chats));

  // The server serves a model now that always thinks the same.
  await b.tap("#cm-effort"); await b.wait("#cm-menu [data-effort='']", 5000);
  await b.click("#cm-menu [data-effort='']");
  await b.until("!/Off/.test(document.querySelector('#cm-effort').textContent)", "the choice to go");
  template = () => "hi";
  await get("/api/accounts?fresh=1");
  await send(3);
  await b.until("/always thinks the same/.test(document.querySelector('#cm-effort')?.title ?? '')", "the line in place of the levels", 20000);
  for (const width of [1280, 390]) {
    await b.viewport(width, 844, width < 700);
    const said = await menu();
    ok(/No choice of how much it thinks: this model always thinks the same\./.test(said) && !(await b.evaluate("!!document.querySelector('#cm-menu [data-effort]')")) && await w.fits(),
      `where there is nothing to choose, one line says why, at ${width}`, said);
    await w.shot(`pi-thinking-none-${width}.png`);
    await b.key("Escape"); await b.gone("#cm-menu", 5000);
  }
} catch (e) {
  error = e;
}
server.close();
await w.done(error);
