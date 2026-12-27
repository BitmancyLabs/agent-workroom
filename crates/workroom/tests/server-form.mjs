// What the page tests of a model server's address share: a stand-in for the server, and the form of Add account that asks it.
import http from "node:http";

const toolCall = { choices: [{ index: 0, finish_reason: "tool_calls", message: { role: "assistant", content: null,
  tool_calls: [{ id: "1", type: "function", function: { name: "get_time", arguments: "{\"city\":\"Paris\"}" } }] } }] };
// Stand-ins in the shape of vLLM's server. With `key`, one answers so only to who brings it.
// `held` gives what its answers wait for, if anything.
export const standIn = async (models, { key, host = "127.0.0.1", held } = {}) => {
  const server = http.createServer((req, res) => {
    req.resume(); req.on("end", async () => {
      await held?.();
      const pages = { "/v1/models": { object: "list", data: models.map((id) => ({ id, owned_by: "vllm", max_model_len: 40960 })) }, "/v1/chat/completions": toolCall };
      const [status, body] = key && req.headers.authorization !== `Bearer ${key}` ? [401, { error: "Unauthorized" }] : pages[req.url] ? [200, pages[req.url]] : [404, {}];
      res.writeHead(status, { "content-type": "application/json" }); res.end(JSON.stringify(body));
    });
  });
  await new Promise((r) => server.listen(0, host, r));
  return server;
};

/** The form, in the page of `w` (kitpage.mjs, `startWorkroom`). `find` asks the server at an address and gives what is said. */
export function serverForm({ b, open }) {
  const input = (name) => `#account-form input[name=${name}]`;
  const value = (name) => b.evaluate(`document.querySelector('${input(name)}').value`);
  const openForm = async () => {
    await open("accounts");
    await b.click("#account-add"); await b.wait("#account-form");
    await b.click("[data-way=server]"); await b.wait("#find-models");
  };
  const answered = () => b.until("/Find its models/.test(document.querySelector('#find-models').innerText) && !!document.querySelector('#find-servers [data-server], #find-models-none, #find-refused')", "the answer to the address");
  const find = async (address) => { await b.type(input("base_url"), address); await b.click("#find-models"); await answered(); return b.text("#find-servers"); };
  return { input, value, openForm, answered, find };
}
