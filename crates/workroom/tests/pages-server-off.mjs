// seconds: 12
// fits: crates/workroom/src/engine/server_off.rs crates/workroom/web-app/src/task/RunsAs.tsx crates/workroom/web-app/src/task/RoomLine.tsx
// A task whose model server is off: its page and its card say that it waits for that, not that it failed; it can go on
// with another account, once and with the request as it was; and it says so no more once the server is back.
//   node pages-server-off.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import { startWorkroom, waitFor, FITS } from "./kitpage.mjs";

// A stand-in for a model server at one port, on and off. With `falls`, the next question brings it down. While it is off
// it keeps its port and ends every connection without an answer, which is off to Workroom too (engine/server_off.rs): a
// port given back could be taken by the server of another test.
let off = false, falls = false;
const server = http.createServer((req, res) => {
  req.resume();
  req.on("end", () => {
    if (req.method === "POST" && falls) { falls = false; down(); return; }
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify(req.method === "GET" ? { data: [{ id: "stand-in" }] }
      : { id: "m", type: "message", role: "assistant", model: "stand-in", content: [{ type: "text", text: "pong" }], stop_reason: "end_turn", usage: { input_tokens: 1, output_tokens: 1 } }));
  });
});
server.on("connection", (socket) => { if (off) socket.destroy(); });
const down = () => { off = true; server.closeAllConnections(); };
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const port = server.address().port;

const w = await startWorkroom("pages-server-off");
const { b, ok, get, post } = w;
const task = async (title, prompt) => {
  const id = (await post("/api/tasks", { project_id: w.project.id, title, prompt, mode: "accept-edits", kind: "mine" })).id;
  await post(`/api/tasks/${id}/start`);
  return id;
};
const waits = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.line?.for === "server" && v; }, "the task to wait for its server", 30000);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };

try {
  await post("/api/accounts", { id: "mine", kind: "claude", label: "Home server", base_url: `http://127.0.0.1:${port}`, model: "stand-in", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  falls = true;
  const cut = await task("Cut by its server", "modelorfail go on");
  await waits(cut);
  const fresh = await task("Not begun", "model hello");
  await waits(fresh);

  await open(fresh);
  await b.until("/Waiting for its model server/.test(document.body.innerText)", "the page to say what it waits for", 20000);
  const said = await b.text("body");
  ok(/The model server of Home server doesn.t answer/i.test(said) && /Take it out of the line/.test(said) && !/Start it now anyway/.test(said),
    "a task that has not begun says what it waits for, and offers no start that could not come", said.slice(0, 900));
  await w.shot("server-off-not-begun.png");

  await open(cut);
  await b.wait("#account-stop[data-why=server]", 20000);
  const stop = await b.text("#account-stop");
  ok(/The model server of Home server doesn’t answer, so this task waits\. It goes on by itself once the server answers/.test(stop) && !/not signed in|usage limit/.test(stop),
    "a task that its server cut says that it waits and goes on by itself, with the way to another account", stop);
  ok(await b.evaluate("!!document.querySelector('#account-stop.info')") && !/Let it go first/.test(await b.text("body")),
    "nothing is wrong, so it is not shown as an error, and nothing is offered that could not help");
  ok(!/turn failed/.test(await b.text("#task-head").catch(() => "")), "its head does not say that it failed");
  for (const [width, height, name] of [[1440, 900, "wide"], [390, 844, "phone"]]) {
    await b.viewport(width, height, width < 500);
    await b.wait("#account-stop", 10000);
    ok(await b.evaluate(FITS), `all of it fits at ${width} px`);
    await w.shot(`server-off-cut-${name}.png`);
  }
  await b.viewport(0, 0);

  // On another account it goes on at once: once, with the request as it was.
  await b.click("#account-stop-move");
  const v = await waitFor(async () => { const t = await get(`/api/tasks/${cut}`); return t.task.state === "idle" && t.turns.length === 2 && t; }, "it to go on there", 60000)
    .catch(() => get(`/api/tasks/${cut}`));
  ok(v.turns.length === 2 && v.queued.length === 0 && !v.task.line && v.turns[1].prompt.endsWith("modelorfail go on") && v.task.kind !== "mine",
    "moved to another account, it goes on there once", JSON.stringify([v.turns.map((t) => [t.state, t.prompt]), v.queued, v.task.line, v.task.kind]));

  // Back again: the other one starts by itself, within the first look or two.
  off = false;
  await open(fresh);
  await waitFor(async () => { const t = await get(`/api/tasks/${fresh}`); return t.task.state === "idle" && t.turns.length === 1; }, "it to start by itself", 120000);
  await b.until("!/Waiting for its model server/.test(document.body.innerText)", "the words to go", 15000);
  ok(true, "once the server answers it runs, and its page says so no more");
} catch (e) { ok(false, "the page checks ran to their end", e.stack ?? String(e)); }
down();
server.close();
await w.done();
