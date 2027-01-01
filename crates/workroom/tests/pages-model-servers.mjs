// seconds: 35
// fits: crates/workroom/src/engine/model_server/* crates/workroom/web-app/src/pages/model-servers.tsx crates/workroom/web-app/src/pages/account-dialog.tsx crates/workroom/web-app/src/lib/modelServer.ts crates/workroom/web-app/src/lib/accountForm.ts crates/workroom/web-app/src/lib/accountSave.ts
// Add account, "Your own model server": "Look for one on this computer" lists what answers at the usual places
// (stand-ins in the shape of llama.cpp's server, vLLM, Ollama and LM Studio, two that ask for a password, one with 500 models,
// two with none to use, three that never answer and one that answers rubbish), a pick fills the form with a name that
// can be saved, the context size is filled in only where the server says it, and "Try it" says whether the model can use
// tools, for as long as somebody waits for it. And what is shown when nothing answers.
// A server that asks for a key is opened, tried and saved with it, and the account's row and menu tell of it. (An address typed
// by the person: pages-server-address.)
//   node pages-model-servers.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import net from "node:net";
import { startWorkroom, FITS } from "./kitpage.mjs";

// A stand-in: `pages` gives an answer ([status, body, headers]) by method and path; anything else is 404.
// With `password`, it answers so only to who gives that, and 401 in the same shape to anybody else.
const asked = [];
const standIn = async (name, pages, password) => {
  const server = http.createServer((req, res) => {
    let sent = ""; req.on("data", (d) => (sent += d));
    req.on("end", () => {
      const { authorization } = req.headers;
      asked.push({ name, what: `${req.method} ${req.url}`, sent: sent ? JSON.parse(sent) : null, authorization });
      const [status, body, headers = {}] = password && authorization !== `Bearer ${password}` ? [401, { error: "Unauthorized" }, LLAMA] : pages[`${req.method} ${req.url}`] ?? [404, { error: { message: "File Not Found" } }];
      res.writeHead(status, { "content-type": "application/json", ...headers });
      res.end(typeof body === "string" ? body : JSON.stringify(body));
    });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return server;
};
const list = (...ids) => [200, { object: "list", data: ids.map((m) => (typeof m === "string" ? { id: m, object: "model" } : m)) }];
const LLAMA = { server: "llama.cpp" };
// A password made up for this run: no file holds it, and a text that shows it shows a fault.
const WORD = `pw-${crypto.randomUUID()}`;
const toolCall = [200, { choices: [{ index: 0, finish_reason: "tool_calls", message: { role: "assistant", content: null,
  tool_calls: [{ id: "1", type: "function", function: { name: "get_time", arguments: "{\"city\":\"Paris\"}" } }] } }] }];

let ollamaLoaded = false;
const ollamaPages = {
  "GET /v1/models": list("qwen3:8b", "big:480b-cloud", "gemma:2b"),
  get "GET /api/ps"() { return [200, { models: ollamaLoaded ? [{ model: "qwen3:8b", name: "qwen3:8b", context_length: 32768 }] : [] }]; },
  get "POST /v1/chat/completions"() {
    if (asked.at(-1).sent.model === "gemma:2b") return [400, { error: { message: "registry.ollama.ai/library/gemma:2b does not support tools" } }];
    ollamaLoaded = true; return toolCall;
  },
};
// Three that take a connection and never answer. `patient` answers only once all three were asked, and is asked before
// them: a look that asked one after the other would not get its answer.
const silent = Array.from({ length: 3 }, () => {
  const server = net.createServer(() => server.emit("asked"));
  server.wasAsked = new Promise((r) => server.once("asked", r));
  return server;
});
const patient = http.createServer((req, res) => void Promise.all(silent.map((s) => s.wasAsked)).then(() => {
  res.writeHead(200, { "content-type": "application/json" }); res.end(JSON.stringify(list("patience")[1]));
}));
// One that keeps a question until the test lets it go (`letGo`), and says which questions were ended before that.
const held = { asked: [], ended: [], waiting: {} };
const holds = http.createServer((req, res) => {
  let sent = ""; req.on("data", (d) => (sent += d));
  req.on("end", () => {
    const say = ([status, body]) => { res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(body)); };
    if (req.method === "GET") return say(req.url === "/v1/models" ? list(...["held-a", "held-b", "held-c"].map((id) => ({ id, owned_by: "vllm", max_model_len: 8192 }))) : [404, {}]);
    const { model } = JSON.parse(sent);
    held.asked.push(model); held.waiting[model] = () => say(toolCall);
    res.on("close", () => { if (!res.writableEnded) held.ended.push(model); });
  });
});
const letGo = (model) => held.waiting[model]();
// Two names that are the same for longer than an id is, and longer than an account's name may be with what is added.
const LONG = ["unsloth/Qwen3-Coder-480B-A35B-Instruct-GGUF:UD-Q4_K_XL", "unsloth/Qwen3-Coder-480B-A35B-Instruct-GGUF:UD-Q8_K_XL-with-a-longer-end-than-most"];
const servers = {
  patient, holds, long: await standIn("long", { "GET /v1/models": list(...LONG.map((id) => ({ id, owned_by: "vllm", max_model_len: 65536 }))) }),
  twin: await standIn("twin", { "GET /v1/models": list({ id: LONG[0], owned_by: "vllm", max_model_len: 65536 }) }),
  unnameable: await standIn("unnameable", { "GET /v1/models": [200, { object: "list", data: [{ id: "/models/My model (1).gguf", owned_by: "llamacpp" }] }, LLAMA] }),
  embeds: await standIn("embeds", {
    "GET /v1/models": list("nomic-embed"),
    "GET /api/v1/models": [200, { models: [{ type: "embedding", key: "nomic-embed", loaded_instances: [] }] }],
  }),
  lockedLlama: await standIn("lockedLlama", {
    "GET /v1/models": [200, { object: "list", data: [{ id: "kept-back", owned_by: "llamacpp" }] }, LLAMA],
    "GET /props?model=kept-back&autoload=false": [200, { total_slots: 1, default_generation_settings: { n_ctx: 24576 } }, LLAMA],
    "POST /v1/chat/completions": toolCall,
  }, WORD),
  llama: await standIn("llama", {
    "GET /v1/models": [200, { object: "list", data: [{ id: "qwen3-coder", owned_by: "llamacpp" }] }, LLAMA],
    "GET /props?model=qwen3-coder&autoload=false": [200, { total_slots: 1, default_generation_settings: { n_ctx: 131072 } }, LLAMA],
    "POST /v1/messages": [200, { type: "message", role: "assistant", stop_reason: "end_turn", content: [{ type: "text", text: "It is noon." }] }, LLAMA],
  }),
  ollama: await standIn("ollama", ollamaPages),
  studio: await standIn("studio", {
    "GET /v1/models": list("qwen/qwen3-30b", "nomic-embed"),
    "GET /api/ps": [200, { error: "Unexpected endpoint or method. (GET /api/ps)" }],
    "GET /api/v1/models": [200, { models: [
      { type: "llm", key: "qwen/qwen3-30b", max_context_length: 262144, loaded_instances: [{ id: "qwen/qwen3-30b", config: { context_length: 16384 } }] },
      { type: "embedding", key: "nomic-embed", loaded_instances: [] }] }],
  }),
  many: await standIn("many", { "GET /v1/models": list(...Array.from({ length: 500 }, (_, n) => ({ id: `team/model-${n}`, owned_by: "vllm", max_model_len: 40960 }))) }),
  locked: await standIn("locked", { "GET /health": [200, {}], "GET /v1/models": [401, { error: "Unauthorized" }] }),
  rubbish: await standIn("rubbish", { "GET /v1/models": [200, "<h1>Welcome</h1>"] }),
  silent0: silent[0], silent1: silent[1], silent2: silent[2],
};
await Promise.all([patient, holds, ...silent].map((s) => new Promise((r) => s.listen(0, "127.0.0.1", r))));
// Read once: a server that is closed has no address any more.
const urls = Object.fromEntries(Object.entries(servers).map(([name, s]) => [name, `http://127.0.0.1:${s.address().port}`]));
const url = (name) => urls[name];
const ports = Object.values(urls).map((u) => u.split(":").at(-1));

const w = await startWorkroom("pages-model-servers", { env: { WORKROOM_TEST_MODEL_PORTS: ports.join(",") } });
const { b, ok, get, choose, press, noDialog } = w;
const value = (name) => b.evaluate(`document.querySelector('#account-form input[name=${name}]').value`);
const form = async () => ({ label: await value("label"), base_url: await value("base_url"), model: await value("model"), context: await value("context_tokens") });
const card = (name) => `[data-server="${url(name)}"]`;
const openForm = async () => {
  await w.open("accounts");
  await b.click("#account-add"); await b.wait("#account-form");
  await b.click("[data-way=server]"); await b.wait("#find-servers-look");
};
const look = async () => {
  await b.click("#find-servers-look");
  await b.until("/Look again/.test(document.querySelector('#find-servers-look').innerText)", "the answer of the look");
};
const tryIt = async () => {
  await b.click("#try-server-go");
  await b.until("!!document.querySelector('#try-server-said, #try-server-refused')", "the answer to Try it");
  return b.text("#try-server");
};

// Waits for something that happens outside the page.
const until = async (is, what) => {
  const end = Date.now() + 60_000;
  while (!(await is())) {
    if (Date.now() > end) throw new Error(`waited a minute for ${what}`);
    await new Promise((r) => setTimeout(r, 20));
  }
};

let error;
try {
  await openForm();
  ok(asked.length === 0, "nothing is asked before the button is pressed", JSON.stringify(asked));

  ok(await b.evaluate(`!!(document.querySelector("#find-servers").compareDocumentPosition(document.querySelector("#account-form input[name=label]")) & Node.DOCUMENT_POSITION_FOLLOWING)`),
    "the button to look for one comes before the name, which a pick fills in");
  const examples = await b.evaluate("[...document.querySelectorAll('#account-form input[placeholder]')].map((e) => e.placeholder).filter(Boolean)");
  ok(examples.length === 6 && examples.every((e) => e.startsWith("for example ")), "the example in an empty field says that it is one", JSON.stringify(examples));

  await look();
  const shown = await b.evaluate("[...document.querySelectorAll('[data-server]')].map((e) => e.dataset.server)");
  ok(shown.includes(url("patient")), "three that never answer do not hold the others back: all are asked at once", JSON.stringify(shown));
  ok(JSON.stringify(shown) === JSON.stringify(["patient", "holds", "long", "twin", "unnameable", "embeds", "lockedLlama", "llama", "ollama", "studio", "many", "locked"].map(url)),
    "every server that answered is listed, and neither the silent ones nor the one that answers rubbish", JSON.stringify(shown));
  const [llama, ollama, studio, locked, lockedLlama, unnameable, embeds] = await Promise.all(["llama", "ollama", "studio", "locked", "lockedLlama", "unnameable", "embeds"].map((n) => b.text(card(n))));
  ok(/llama\.cpp/.test(llama) && llama.includes(url("llama").slice(7)) && /qwen3-coder/.test(llama) && /takes conversations up to 131,072 tokens, says the server/.test(llama),
    "a server is listed with its program, its address, its model and the size it says", llama);
  ok(/Ollama/.test(ollama) && !/says the server/.test(ollama) && ollama.match(/its size is known once the model is loaded/g)?.length === 2 && /runs on Ollama’s servers, not on this computer/.test(ollama),
    "a size the server does not say yet is said to come once the model is loaded, and a model that runs elsewhere is said so", ollama);
  ok(/LM Studio/.test(studio) && /16,384/.test(studio) && !/262,144|nomic/.test(studio), "LM Studio's size is the one it gives, not the most the model could take", studio);
  ok(/^A server\b/.test(locked) && /There is a server here that asks for an API key\. If it is your model server, give the key to see its models\./.test(locked),
    "a server that only asks for a password is not called a model server", locked);
  ok(/^llama\.cpp/.test(lockedLlama) && /There is a server here, and it asks for an API key\. Give it to see its models\./.test(lockedLlama), "one that says what it is is named", lockedLlama);
  ok(/It has a model, but Workroom can’t use its name/.test(unnameable) && /--alias/.test(unnameable) && !/no model yet/.test(unnameable), "a model whose name no account can hold is not told as no model", unnameable);
  ok(/only help a search/.test(embeds) && !/no model yet/.test(embeds), "models that only make embeddings are told as that", embeds);
  await w.shot("servers-found.png");

  // A pick fills the form; the person can still change every value.
  await b.click(`${card("llama")} [data-model="qwen3-coder"]`);
  const filled = await form();
  ok(filled.base_url === url("llama") && filled.model === "qwen3-coder" && filled.context === "131072" && filled.label === "qwen3-coder on this machine",
    "a pick fills in the address, the model, the size the server says, and a name", JSON.stringify(filled));
  ok(/The server says it takes conversations up to 131,072 tokens\./.test(await b.text("#context-said")), "the form says that the size is the server's own word", await b.text("#context-said"));

  const next = () => b.text("#find-servers-next");
  ok((await next()) === "The fields below are filled in. Next, press “Try it”.", "after a pick, one line says that the fields are filled in and what comes next", await next());

  // A model that only writes, asked over the API that Claude Code speaks.
  await b.click("[data-name=server-kind][data-value=claude]");
  const words = await tryIt();
  const question = asked.findLast((a) => a.what === "POST /v1/messages")?.sent;
  ok(/didn't use the tool/.test(words) && /can't do tasks/.test(words), "Try it says that a model that uses no tool probably can't do tasks", words);
  ok(question?.model === "qwen3-coder" && question.tools?.length === 1 && question.messages.length === 1, "it asks one question with one tool", JSON.stringify(question));
  await b.type("#account-form input[name=model]", "another");
  ok(!(await b.evaluate("!!document.querySelector('#try-server-said, #context-said')")), "what was said of one model is not shown for another");

  // A size the server says only once the model is loaded: empty until then, filled by Try it.
  await b.click(`${card("ollama")} [data-model="qwen3:8b"]`);
  const unsaid = await form();
  ok(unsaid.context === "" && unsaid.label === "qwen3:8b on this machine" && /The server doesn’t say it yet: it is known once the model is loaded/.test(await b.text("#context-said")),
    "with no size said the field is empty, never the last one's, and the form says so", `${JSON.stringify(unsaid)} ${await b.text("#context-said")}`);
  ok(/filled in\. Next, press “Try it”: it loads the model too, and then its size is known\./.test(await next()), "where the size is known only once the model is loaded, that line says that Try it does that", await next());
  await b.click("[data-name=server-kind][data-value=model]");
  const works = await tryIt();
  ok(/It works/.test(works), "Try it says that a model that uses the tool can do tasks", works);
  await b.until("document.querySelector('#account-form input[name=context_tokens]').value === '32768'", "the size to be filled in");
  ok(/The server says it takes conversations up to 32,768 tokens\./.test(await b.text("#context-said")), "the size the server says once the model is loaded is filled in", await b.text("#context-said"));
  await b.click(`${card("ollama")} [data-model="gemma:2b"]`);
  const refused = await tryIt();
  ok(/takes no tools for this model/.test(refused) && /does not support tools/.test(refused), "a server that refuses tools for a model is said so, with its own words", refused);

  // Five hundred models are one menu with a search.
  await b.click(`${card("many")} button`);
  await b.type("[data-slot=popover-content] input", "model-499");
  await choose("team/model-499");
  const last = await form();
  ok(last.model === "team/model-499" && last.context === "40960" && last.label === "model-499 on this machine", "one of 500 models is found by its name", JSON.stringify(last));

  await b.viewport(390, 844);
  ok(await b.evaluate(FITS) && await b.evaluate("(() => { const d = document.querySelector('[data-slot=dialog-content]'); return d.scrollWidth <= d.clientWidth; })()"), "on a phone, the servers found fit the dialog");
  await w.shot("servers-found-phone.png");
  await b.viewport();

  // An answer that comes after the values changed: neither shown nor filled in.
  const ask = async (model) => {
    await b.type("#account-form input[name=base_url]", url("holds"));
    await b.type("#account-form input[name=model]", model);
    await b.type("#account-form input[name=context_tokens]", "");
    await b.click("#try-server-go");
    await until(() => held.asked.includes(model), `the question to ${model}`);
  };
  const said = () => b.evaluate("!!document.querySelector('#try-server-said, #try-server-refused, #context-said')");
  const answered = () => b.evaluate("performance.getEntriesByType('resource').filter((e) => e.name.endsWith('/api/model-servers/try')).length");
  await ask("held-a");
  await b.type("#account-form input[name=model]", "another");
  const before = await answered();
  letGo("held-a");
  await until(async () => (await answered()) > before, "the late answer to reach the page");
  await b.settle();
  ok(!(await said()) && (await value("context_tokens")) === "", "an answer that comes after the values changed is not shown and fills in nothing", await b.text("#try-server"));

  // The same after another model was picked: what is said of the picked one's size stays.
  held.asked.length = 0;
  await ask("held-a");
  await b.click(`${card("llama")} [data-model="qwen3-coder"]`);
  const earlier = await answered();
  letGo("held-a");
  await until(async () => (await answered()) > earlier, "the late answer to reach the page");
  await b.settle();
  ok(/up to 131,072 tokens/.test(await b.evaluate("document.querySelector('#context-said')?.innerText ?? ''")) && (await value("context_tokens")) === "131072",
    "an answer about one model leaves the line about another's size alone", await b.text("#account-form"));

  // A question nobody waits for ends, at the server too: for another press with other values, and for a closed dialog.
  held.asked.length = 0;
  await b.evaluate("(() => { const send = window.fetch; window.tries = []; window.fetch = (path, how) => { if (path === '/api/model-servers/try') window.tries.push(how); return send(path, how); }; })()");
  await ask("held-b");
  await ask("held-c");
  await until(() => held.ended.includes("held-b"), "the earlier question to end at the server");
  const tries = await b.evaluate("window.tries.map((t) => ({ org: t.headers['workroom-org'], stopped: t.signal.aborted }))");
  ok(JSON.stringify(tries) === '[{"org":"default","stopped":true},{"org":"default","stopped":false}]', "a question that is stopped names the open organization as any other does", JSON.stringify(tries));
  ok(!held.ended.includes("held-c"), "a press with other values ends the earlier question, and not the new one", JSON.stringify(held.ended));
  letGo("held-c");
  await b.until("!!document.querySelector('#try-server-said')", "the answer to the second question");
  ok((await value("context_tokens")) === "8192", "the later question gets its answer");
  held.asked.length = 0; held.ended.length = 0;
  await ask("held-a");
  await press("Cancel"); await noDialog();
  await until(() => held.ended.includes("held-a"), "the question of a closed dialog to end at the server");
  ok(true, "closing the dialog ends its question");

  // A name typed while the server is asked: the pick that comes with the answer keeps it. The server answers at once, as
  // Workroom waits for one only so long, and the page's answer is held back here, as on a slow line.
  await openForm();
  await b.type("#account-form input[name=base_url]", url("twin"));
  await b.evaluate(`(() => { const real = window.asBefore = window.fetch; const free = new Promise((go) => { window.letGo = go; });
    window.fetch = async (...a) => { const r = await real(...a); if (String(a[0]?.url ?? a[0]).includes("/api/model-servers/find")) { window.isHeld = true; await free; } return r; }; })()`);
  await b.click("#find-models");
  await b.until("window.isHeld === true", "the answer to have come and be held back");
  await b.type("#account-form input[name=label]", "Mine as I type");
  await b.evaluate("window.letGo(); 1");
  await b.until(`document.querySelector('#account-form input[name=model]').value === ${JSON.stringify(LONG[0])}`, "the answer to fill in the form");
  await b.settle();
  ok((await value("label")) === "Mine as I type", "a name typed while the server is asked is still there when the pick comes", await value("label"));
  await b.evaluate("window.fetch = window.asBefore; 1");
  await press("Cancel"); await noDialog();

  // Names that are too long, or the same for longer than an id is, and one model on two servers: each can be saved.
  const labels = [];
  for (const [name, model] of [["long", LONG[0]], ["long", LONG[1]], ["twin", LONG[0]]]) {
    await openForm(); await look();
    await b.click(`${card(name)} [data-model="${model}"]`);
    labels.push(await value("label"));
    await b.click("#account-form-save");
    await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '') || !!document.querySelector('#account-form [role=alert]')", "the account to be added or refused");
    ok(/Account added/.test(await b.text("[data-slot=dialog-content]")), `a pick can be saved as it is: ${labels.at(-1)}`, await b.text("[data-slot=dialog-content]"));
    await press("Done"); await noDialog();
  }
  ok(labels.every((l) => l.length <= 60) && new Set(labels).size === 3, "each has a name of its own that an account can have", JSON.stringify(labels));
  ok(labels[1].includes("…") && labels[1].endsWith("than-most"), "a name that is cut keeps its end", labels[1]);
  const long = (await get("/api/accounts")).accounts.filter((a) => LONG.includes(a.model));
  ok(long.length === 3 && new Set(long.map((a) => a.id)).size === 3 && long.every((a) => a.id.length <= 32), "and each has an id of its own", JSON.stringify(long.map((a) => a.id)));

  // Nothing else was saved so far; saving takes what the form says.
  await openForm(); await look();
  ok(!(await get("/api/accounts")).accounts.some((a) => a.base_url && !LONG.includes(a.model)), "looking and trying save nothing");
  await b.click(`${card("llama")} [data-model="qwen3-coder"]`);
  await b.type("#account-form input[name=label]", "Mine");
  await b.click(`${card("studio")} [data-model="qwen/qwen3-30b"]`);
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  const saved = (await get("/api/accounts")).accounts.find((a) => a.id === "mine");
  ok(saved?.base_url === url("studio") && saved.model === "qwen/qwen3-30b" && saved.context_tokens === 16384, "the account is saved as the form says, under the name the person typed", JSON.stringify(saved));
  await press("Done"); await noDialog();

  // A server that asks for a password: found, opened with it, tried with it, and saved with it as one account.
  const unlock = async (name, word) => {
    await b.type(`${card(name)} input[name=found-password]`, word);
    await b.click(`${card(name)} [data-unlock]`);
    await b.until(`!!document.querySelector('${card(name)} [role=alert], ${card(name)} [data-model]')`, "the answer to the password");
  };
  await openForm(); await look();
  await unlock("locked", "anything");
  ok(/It didn’t accept this key\./.test(await b.text(card("locked"))), "a password that a server doesn't accept is said beside it", await b.text(card("locked")));
  await unlock("lockedLlama", "not-it");
  ok(/It didn’t accept this key\./.test(await b.text(card("lockedLlama"))), "a wrong password can be typed again");
  await b.type(`${card("lockedLlama")} input[name=found-password]`, "");
  await unlock("lockedLlama", WORD);
  ok(/kept-back/.test(await b.text(card("lockedLlama"))) && /24,576/.test(await b.text(card("lockedLlama"))), "with its password a server shows its models and its size, in its place in the list", await b.text(card("lockedLlama")));
  await b.click(`${card("lockedLlama")} [data-model="kept-back"]`);
  ok((await value("password")) === WORD && (await b.evaluate("document.querySelector('#account-form input[name=password]').type")) === "password", "a pick takes the password along, and the form does not show it");
  await b.click("[data-name=server-kind][data-value=model]");
  const opened = await tryIt();
  ok(/It works/.test(opened) && asked.findLast((a) => a.what === "POST /v1/chat/completions").authorization === `Bearer ${WORD}`, "Try it asks with the password", opened);
  await b.type("#account-form input[name=password]", "not-it");
  ok(!(await b.evaluate("!!document.querySelector('#try-server-said')")), "what was said with one password is not shown for another");
  ok(/didn't accept the key/.test(await tryIt()), "Try it says that the server didn't accept the password", await b.text("#try-server"));
  await b.type("#account-form input[name=password]", "");
  ok(/asks for an API key/.test(await tryIt()), "and that it asks for one", await b.text("#try-server"));
  await b.type("#account-form input[name=password]", "two words");
  await b.click("#account-form-save");
  ok(/one word, with no space/.test(await b.text("#account-form")), "a password with a space is not sent");
  await b.type("#account-form input[name=password]", WORD);
  await b.type("#account-form input[name=label]", "Locked");
  await w.shot("server-password.png");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  ok(/accepts it/.test(await b.text("[data-slot=dialog-content]")) && !/asks for an API key/.test(await b.text("[data-slot=dialog-content]")), "saving says that the server accepts it", await b.text("[data-slot=dialog-content]"));
  await press("Done"); await noDialog();
  const locked1 = (await get("/api/accounts")).accounts.find((a) => a.id === "locked");
  ok(locked1?.wants_password === true && locked1.key?.usable === true && locked1.usage?.model_listed === true && !JSON.stringify(locked1).includes(WORD), "the account asks with its password, and nothing tells it", JSON.stringify(locked1).replace(WORD, "THE WORD"));

  // Its form again: the password is not shown, stays as it is, and is asked with; another address needs it again.
  const edit = async () => { await b.click("#account-list li[data-account=locked] button[aria-label^='More for']"); await b.click("#account-edit-locked"); await b.wait("#account-form"); };
  await edit();
  ok((await value("password")) === "" && /A key is kept for it\./.test(await b.text("#account-form")), "the form says that a password is kept, and does not show it");
  ok(/It works/.test(await tryIt()), "Try it asks with the kept one");
  await b.type("#account-form input[name=base_url]", url("studio"));
  await b.click("#account-form-save");
  ok(/for the old address alone/.test(await b.text("#account-form")), "for another address the password is asked for again");
  await press("Cancel"); await noDialog();
  const row = () => b.text("#account-list li[data-account=locked]");
  const menu = async () => { await b.click("#account-list li[data-account=locked] button[aria-label^='More for']"); await b.click("#account-key-locked"); await b.wait("[data-slot=dialog-content] input[name=key]"); };
  await menu();
  ok(/Replace the key of Locked/.test(await b.text("[data-slot=dialog-content]")), "the account's menu replaces the password");
  await b.type("[data-slot=dialog-content] input[name=key]", "not-it");
  await press("Keep key");
  await b.until("/did not accept it/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the server's word on it");
  await press("Cancel"); await noDialog();
  await b.until("/didn’t accept the key/.test(document.querySelector('#account-list li[data-account=locked]').innerText)", "the row to say so");
  ok(/Key refused/.test(await row()), "a password that the server doesn't accept is said on the account's row", await row());
  await w.shot("password-refused.png");
  await menu();
  await b.type("[data-slot=dialog-content] input[name=key]", WORD);
  await press("Keep key"); await noDialog();
  await b.until("!/Key refused/.test(document.querySelector('#account-list li[data-account=locked]').innerText)", "the row to be well again");
  // The server asks for none any more.
  await edit();
  await b.click("#account-password-keep");
  ok(/takes the key away/.test(await b.text("#account-form")), "the form says that saving takes the password away");
  await b.click("#account-form-save");
  await b.until("/Asks for a key/.test(document.querySelector('#account-list li[data-account=locked]')?.innerText ?? '')", "the row to say that the server asks for one");
  ok((await get("/api/accounts")).accounts.find((a) => a.id === "locked").wants_password === false, "an account can go without its password again");
  if (await b.evaluate("!!document.querySelector('[data-slot=dialog-content]')")) { await press("Done"); await noDialog(); }

  // Nothing answers any more: each hangs up on whoever connects. None is closed, as another test could take its port.
  for (const s of Object.values(servers)) { s.prependListener("connection", (c) => c.destroy()); s.closeAllConnections?.(); }
  await openForm();
  await look();
  const none = await b.text("#find-servers");
  const links = await b.evaluate("[...document.querySelectorAll('#find-servers-none a')].map((a) => a.href)");
  ok(/No model server answered at the usual addresses on this computer, or near them \(ports 8001 to 8099\)\./.test(none) && /asks for a key may be left out: type its address above/.test(none) && JSON.stringify(links) === '["https://ollama.com/download","https://lmstudio.ai/download"]',
    "when nothing answers it says so, with where to get Ollama or LM Studio", `${none} ${links}`);
  await w.shot("servers-none.png");
  // Nobody listens at another loopback address with a port that a stand-in still has at 127.0.0.1.
  await b.type("#account-form input[name=base_url]", url("llama").replace("127.0.0.1", "127.77.0.1"));
  await b.type("#account-form input[name=model]", "qwen3-coder");
  ok(/Nothing answers at/.test(await tryIt()), "Try it says when no server answers", await b.text("#try-server"));
  await b.type("#account-form input[name=base_url]", w.url.replace(/\/$/, ""));
  ok(/Workroom's own page/.test(await tryIt()), "Workroom's own page is not tried as a model server", await b.text("#try-server"));
} catch (e) {
  error = e;
}
for (const s of Object.values(servers)) { s.closeAllConnections?.(); s.close(); }
await w.done(error);
