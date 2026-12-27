// seconds: 12
// fits: crates/workroom/src/engine/model_server/* crates/workroom/web-app/src/pages/model-servers.tsx crates/workroom/web-app/src/pages/server-password.tsx crates/workroom/web-app/src/pages/account-dialog.tsx
// Add account, a model server of the person's own, as somebody does it who knows its address and port and nothing else:
// they type them, press Enter, and the model, its size and a name are filled in; with a key where the server wants one; and
// where nothing is found the form says why. Changing the account later asks its server in the same way.
//   node pages-server-address.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import net from "node:net";
import os from "node:os";
import { startWorkroom, FITS } from "./kitpage.mjs";

const WORD = `kk-${crypto.randomUUID()}`;
const toolCall = { choices: [{ index: 0, finish_reason: "tool_calls", message: { role: "assistant", content: null,
  tool_calls: [{ id: "1", type: "function", function: { name: "get_time", arguments: "{\"city\":\"Paris\"}" } }] } }] };
// Stand-ins in the shape of vLLM's server. With `key`, one answers so only to who brings it.
// `slow` holds its answers back while it is set.
let slow = null;
const vllm = async (models, key, host = "127.0.0.1") => {
  const server = http.createServer((req, res) => {
    req.resume(); req.on("end", async () => {
      await slow;
      const pages = { "/v1/models": { object: "list", data: models.map((id) => ({ id, owned_by: "vllm", max_model_len: 40960 })) }, "/v1/chat/completions": toolCall };
      const [status, body] = key && req.headers.authorization !== `Bearer ${key}` ? [401, { error: "Unauthorized" }] : pages[req.url] ? [200, pages[req.url]] : [404, {}];
      res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(body));
    });
  });
  await new Promise((r) => server.listen(0, host, r));
  return server;
};
const servers = { one: await vllm(["Qwen/Qwen3-Coder"]), two: await vllm(["big-one", "small-one"]), locked: await vllm(["kept-back"], WORD) };
// This machine's own address on its network stands for another computer there.
const FAR = Object.values(os.networkInterfaces()).flat().map((a) => a.address).find((a) => /^(10|192\.168|172\.(1[6-9]|2\d|3[01]))\./.test(a));
if (!FAR && process.env.CI) throw new Error("this machine has no address on a private network");
const far = FAR && await vllm(["far-away"], WORD, FAR), next = FAR && await vllm(["next-door"], WORD, FAR);
// A port that nobody listens at, held so that nothing else takes it.
const nobody = net.createServer(); await new Promise((r) => nobody.listen(0, "127.0.0.2", r));
const at = (name) => `127.0.0.1:${servers[name].address().port}`;

const w = await startWorkroom("pages-server-address", { env: { WORKROOM_TEST_MODEL_PORTS: [servers.one, ...(next ? [next] : [])].map((s) => s.address().port).join(",") } });
const { b, ok, get, press, noDialog } = w;
const input = (name) => `#account-form input[name=${name}]`;
const value = (name) => b.evaluate(`document.querySelector('${input(name)}').value`);
const form = async () => ({ address: await value("base_url"), model: await value("model"), context: await value("context_tokens"), name: await value("label") });
const openForm = async () => {
  await w.open("accounts");
  await b.click("#account-add"); await b.wait("#account-form");
  await b.click("[data-way=server]"); await b.wait("#find-models");
};
const answered = () => b.until("/Find its models/.test(document.querySelector('#find-models').innerText) && !!document.querySelector('#find-servers [data-server], #find-models-none, #find-refused')", "the answer to the address");
// Asked while the server holds its answer back. Not `b.click`: that waits up to 3 s for the page to be still, and after 3 s
// Workroom gives the server up, so the question could be over before anything looks at it.
const begin = async () => { await b.evaluate("document.querySelector('#find-models').click()"); await b.wait("#find-models[aria-disabled=true]"); };
const find = async (address) => { await b.type(input("base_url"), address); await b.click("#find-models"); await answered(); return b.text("#find-servers"); };

let error;
try {
  await openForm();
  ok((await b.evaluate("document.querySelector('#find-servers input').name")) === "base_url", "the address is the first thing the form asks for");
  await b.click("#find-models"); await answered();
  ok(/Give the server’s address first, such as 192\.0\.2\.50:8000\./.test(await b.text("#find-servers")), "with no address the form says what to give");
  await w.shot("address-empty.png");

  // An address, Enter, and all the rest is there.
  await b.type(input("base_url"), at("one"));
  await b.key("Enter"); await answered();
  const filled = await form();
  ok(filled.address === `http://${at("one")}` && filled.model === "Qwen/Qwen3-Coder" && filled.context === "40960" && filled.name === "Qwen3-Coder on this machine",
    "from the address alone, Enter fills in the model, its size and a name", JSON.stringify(filled));
  ok(/The fields below are filled in\. Next, press “Try it”\./.test(await b.text("#find-servers")) && !(await b.evaluate("/Account added/.test(document.body.innerText)")), "Enter there asks the server and does not save");
  await w.shot("address-found.png");
  for (const [width, height, name] of [[950, 865, "middle"], [710, 865, "narrow"], [390, 844, "phone"]]) {
    await b.viewport(width, height);
    ok(await b.evaluate(FITS) && await b.evaluate("(() => { const d = document.querySelector('[data-slot=dialog-content]'); return d.scrollWidth <= d.clientWidth; })()"), `the form fits a window ${width} wide`);
    await w.shot(`address-found-${name}.png`);
  }
  await b.viewport();
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  const saved = (await get("/api/accounts")).accounts.find((a) => a.model === "Qwen/Qwen3-Coder");
  ok(saved?.base_url === `http://${at("one")}` && saved.context_tokens === 40960, "and the account can be saved as it is", JSON.stringify(saved));
  await press("Done"); await noDialog();

  // Several models: the person chooses.
  await openForm();
  ok(/2 models/.test(await find(at("two"))) && (await value("model")) === "", "of several models none is chosen for the person", await b.text("#find-servers"));
  await b.click("#find-servers [data-model=small-one]");
  ok((await value("model")) === "small-one", "a click chooses one");
  await b.type(input("base_url"), at("one"));
  ok(!(await b.evaluate("!!document.querySelector('#find-servers [data-server]')")), "what one address gave is not shown for another");

  // Nothing there, and an address that is none.
  const none = await find(`127.0.0.3:${nobody.address().port}`);
  ok(/Nothing answers at 127\.0\.0\.3:\d+\. Is the server running, and is \d+ its port\?/.test(none), "where nothing answers the form says so, and what to look at", none);
  await w.shot("address-none.png");
  const path = await find("gpu-box:8000/llm");
  ok(/behind a path is not supported yet/.test(path), "an address that can't be used is said to be one, with why", path);

  // Words changed while the server is asked are the person's: its late answer writes over none of them.
  let letGo; slow = new Promise((r) => { letGo = r; });
  await b.type(input("model"), ""); await b.type(input("base_url"), at("one"));
  await begin();
  await b.type(input("base_url"), "192.0.2.50:8000");
  ok(/Find its models/.test(await b.text("#find-models")), "another address ends the question on its way");
  await b.type(input("base_url"), at("one")); await begin();
  await b.type(input("model"), "my-own");
  slow = null; letGo(); await answered();
  const late = await form();
  ok(late.address === at("one") && late.model === "my-own", "a model typed meanwhile stays", JSON.stringify(late));
  await b.type(input("model"), ""); slow = new Promise((r) => { letGo = r; });
  await begin();
  await b.type(input("context_tokens"), "8192");
  slow = null; letGo(); await answered();
  ok((await value("context_tokens")) === "8192", "and so does a size");
  await b.type(input("context_tokens"), "");

  // With no port the usual ones are asked; what the computer is called stays with it.
  await b.type(input("runs_on"), "Workstation");
  await find("127.0.0.1");
  const usual = await form();
  ok(usual.address === `http://${at("one")}` && (await value("runs_on")) === "Workstation", "from a computer's address alone its server is found, and the computer keeps its name", JSON.stringify(usual));
  await b.type(input("runs_on"), ""); await b.type(input("model"), ""); await b.type(input("context_tokens"), "");

  // A key: wanted, wrong, right.
  const wants = await find(at("locked"));
  ok(/This server asks for an API key\. Give it above, then press “Find its models” again\./.test(wants), "a server that wants a key is said to", wants);
  await b.type(input("password"), "not-it");
  ok(/The server didn’t accept the key\./.test(await find(at("locked"))), "a wrong key is said to be one", await b.text("#find-servers"));
  await w.shot("address-key.png");
  await b.type(input("password"), WORD);
  await find(at("locked"));
  ok((await value("model")) === "kept-back" && (await value("password")) === WORD, "with the right one the model is filled in, and the key stays in the form");
  await b.click("[data-name=server-kind][data-value=model]");
  await b.click("#try-server-go");
  await b.until("!!document.querySelector('#try-server-said, #try-server-refused')", "the answer to Try it");
  ok(/It works/.test(await b.text("#try-server")), "and it can be tried", await b.text("#try-server"));
  await b.type(input("label"), "Locked");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  await press("Done"); await noDialog();

  // On another computer with no https: the key waits for a yes, which is asked with what it means.
  if (far) {
  await openForm();
  const farAt = `${FAR}:${far.address().port}`;
  await b.type(input("password"), WORD);
  const asks = await find(farAt);
  ok(/yours was not sent: nothing is encrypted on the way/.test(asks) && /Others on the same network could read the key/.test(await b.text("#key-unencrypted")),
    "for a server with no https the key is held back, and the form asks with what it means", asks);
  await w.shot("address-unencrypted.png");
  await b.viewport(390, 844);
  ok(await b.evaluate(FITS), "that fits a phone"); await w.shot("address-unencrypted-phone.png");
  await b.viewport();
  await b.type(input("base_url"), "192.0.2.7:8000");
  ok(!(await b.evaluate("!!document.querySelector('#key-unencrypted')")), "it is not asked for another address");
  await find(farAt);
  await b.click("#key-unencrypted-yes");
  await b.until(`document.querySelector('${input("model")}').value !== ""`, "the model to be filled in");
  ok((await value("model")) === "far-away" && (await b.evaluate("document.querySelector('#key-unencrypted [role=switch]').getAttribute('aria-checked')")) === "true", "with the yes the models are read", await value("model") + await b.evaluate("document.querySelector('#key-unencrypted')?.outerHTML"));
  const yes = "#key-unencrypted [role=switch]";
  await b.click(yes);
  ok((await b.evaluate(`document.querySelector('${yes}').getAttribute('aria-checked')`)) === "false", "taken back, the question stays to be answered again");
  await b.click(yes); await b.wait(`${yes}[aria-checked=true]`); await answered();
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  const away = (await get("/api/accounts")).accounts.find((a) => a.model === "far-away");
  ok(away?.key_unencrypted === true && away.usage.ok === true, "and the account is saved with it", JSON.stringify(away?.usage));
  await press("Done"); await noDialog();
  // The same account on another server there, known by its address alone: a yes of its own, given once.
  await b.click(`#account-list li[data-account="${away.id}"] button[aria-label^='More for']`); await b.click(`#account-edit-${away.id}`); await b.wait("#account-form");
  await b.type(input("password"), WORD);
  await b.type(input("model"), "");
  await find(FAR);
  await b.click("#key-unencrypted-yes");
  await b.until(`document.querySelector('${input("model")}').value === "next-door"`, "the other server's model to be filled in");
  ok((await b.evaluate(`document.querySelector('${yes}').getAttribute('aria-checked')`)) === "true", "the yes for an address with no port holds for the server that was found there");
  await b.click("#account-form-save"); await b.until("!document.querySelector('#account-form')", "the account to be saved");
  const moved = (await get("/api/accounts")).accounts.find((a) => a.id === away.id);
  ok(moved.base_url === `http://${FAR}:${next.address().port}` && moved.key_unencrypted === true && moved.usage.ok === true, "and the account is saved with the new server and its own yes", JSON.stringify(moved.usage));
  if (await b.evaluate("!!document.querySelector('[data-slot=dialog-content]')")) await press("Done");
  await noDialog();
  } else console.log("NOT CHECKED: this machine has no address on a private network");

  // Its form later: the kept key is asked with, and the model it names stays.
  await b.click("#account-list li[data-account=locked] button[aria-label^='More for']"); await b.click("#account-edit-locked"); await b.wait("#account-form");
  ok(!(await b.evaluate("!!document.querySelector('#find-servers-look')")), "an account that is there is not looked for on this computer");
  await b.click("#find-models"); await answered();
  ok(/kept-back/.test(await b.text("#find-servers [data-server]")) && (await value("password")) === "", "its server is asked with the key that is kept, which is not shown", await b.text("#find-servers"));
  await w.shot("address-edit.png");
  await b.type(input("base_url"), at("locked"));
  ok(/A key is kept for it\./.test(await b.text("#account-password-kept")), "the same address without its http:// is the same server's");
  const other = await find(at("one"));
  ok(/for the old address alone\./.test(await b.text("#account-password-kept")) && /Qwen3-Coder/.test(other), "at another address the kept key is said to be the old one's, and the server is asked without it", other);
} catch (e) {
  error = e;
}
nobody.close(); if (far) Object.assign(servers, { far, next });
for (const s of Object.values(servers)) { s.closeAllConnections?.(); s.close(); }
await w.done(error);
