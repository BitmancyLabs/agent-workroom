// The extension that gives Pi the task's tools (crates/agent/src/pi_tools.mjs), judged here in Node with a stand-in for
// Pi's extension API and tests/fake_mcp.py as the servers. Needs Node.js and Python 3.
//   node pi-tools.mjs
import assert from "node:assert/strict";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const at = (path) => fileURLToPath(new URL(path, import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "pi-tools-"));
copyFileSync(at("../../agent/src/pi_tools.mjs"), join(dir, "workroom-tools.mjs"));
const server = (name, more = {}) => ({ name, command: "python3", args: [at("fake_mcp.py"), name], env: [], ...more });
writeFileSync(join(dir, "servers.json"), JSON.stringify([
  server("workroom"), server("docs", { env: [{ name: "DOCS_LANG", value: "en" }] }), server("gone", { command: join(dir, "no-such-program") }),
]));

const tools = new Map(), events = {}, asked = [], notices = [];
let answer = true;
const ctx = { ui: { confirm: async (title, message) => { asked.push(`${title} | ${message}`); return answer; }, notify: (text) => notices.push(text) } };
process.env.WORKROOM_MARKS_MESSAGES = "1";
const { default: extension } = await import(pathToFileURL(join(dir, "workroom-tools.mjs")).href);
// Every handler of an event is called, as Pi does.
const on = (name, then) => { const was = events[name]; events[name] = was ? (...given) => { was(...given); then(...given); } : then; };
await extension({ registerTool: (tool) => tools.set(tool.name, tool), on });
const call = async (name, text, signal) => (await tools.get(name).execute("1", { text }, signal, undefined, ctx)).content[0].text;

let checks = 0;
const check = async (what, test) => { await test(); checks += 1; console.log(`ok     ${what}`); };
try {
  await check("each server's tools are Pi's, named as other agents know them", () => {
    assert.ok(["mcp__workroom__echo", "mcp__docs__echo", "mcp__docs__env"].every((name) => tools.has(name)), [...tools.keys()].join());
  });
  await check("Workroom's own tool is called with no question here", async () => {
    assert.equal(await call("mcp__workroom__echo", "hi"), "echo: hi");
    assert.deepEqual(asked, []);
  });
  await check("a tool the person added is asked about first, in the words Workroom reads as that call", async () => {
    assert.equal(await call("mcp__docs__env", "DOCS_LANG"), "en");
    assert.deepEqual(asked, ['Use a tool | Allow tool mcp__docs__env with {"text":"DOCS_LANG"}?']);
  });
  await check("a call the person refuses is not made", async () => {
    answer = false;
    await assert.rejects(call("mcp__docs__echo", "hi"), /did not allow/);
  });
  await check("a turn that is stopped stops the call", async () => {
    await assert.rejects(call("mcp__workroom__echo", "hi", AbortSignal.abort()), /stopped/);
  });
  await check("a server that does not start is said once, and the others are there", () => {
    events.session_start({}, ctx);
    events.session_start({}, ctx);
    assert.equal(notices.length, 1);
    assert.match(notices[0], /The tool gone is not there in this turn/);
  });
  await check("a service's tool, which Workroom answers for, is not asked about here: Workroom asks where the call arrives", async () => {
    const AT = '"/opt/workroom/bin/workroom-tools"', source = readFileSync(join(dir, "workroom-tools.mjs"), "utf8");
    assert.ok(source.includes(`const AT_WORKROOM = ${AT};`));
    writeFileSync(join(dir, "again.mjs"), source.replace(AT, '"python3"'));
    const { default: again } = await import(pathToFileURL(join(dir, "again.mjs")).href);
    asked.length = 0;
    const own = new Map(), on = {};
    await again({ registerTool: (tool) => own.set(tool.name, tool), on: (name, then) => { on[name] = then; } });
    assert.equal((await own.get("mcp__docs__echo").execute("1", { text: "hi" }, undefined, undefined, ctx)).content[0].text, "echo: hi");
    assert.deepEqual(asked, []);
    on.session_shutdown?.();
  });
  await check("where a message of the model's begins and ends is said, and nobody else's", () => {
    notices.length = 0;
    for (const role of ["user", "assistant", "toolResult", "custom"]) {
      events.message_start({ message: { role } }, ctx);
      events.message_end({ message: { role } }, ctx);
    }
    assert.deepEqual(notices, ["workroom: the model writes", "workroom: the model has written"]);
    assert.equal(process.env.WORKROOM_MARKS_MESSAGES, undefined, "the programs Pi starts are not told");
  });
  await check("what each request to the model used is said once, and nothing where the server counts none", () => {
    const usage = (input, output, cacheRead = 0) => ({ input, output, cacheRead, cacheWrite: 0, totalTokens: input + output + cacheRead });
    const entries = [{ type: "usage", id: "old", usage: usage(9, 9) }];
    const withEntries = { ...ctx, sessionManager: { getEntries: () => entries } };
    events.session_start({}, withEntries);
    notices.length = 0;
    events.message_end({ message: { role: "assistant", usage: usage(26, 36, 675) } }, withEntries);
    events.message_end({ message: { role: "assistant", usage: usage(0, 0) } }, withEntries);
    events.message_end({ message: { role: "toolResult", usage: usage(5, 6) } }, withEntries);
    events.message_end({ message: { role: "toolResult" } }, withEntries);
    events.session_compact({ compactionEntry: { usage: usage(7, 8) } }, withEntries);
    events.session_compact({ compactionEntry: {} }, withEntries);
    entries.push({ type: "usage", id: "new", usage: usage(3, 4) }, { type: "message", id: "m" });
    events.agent_end({}, withEntries);
    entries.push({ type: "usage", id: "newer", usage: usage(1, 2) });
    events.agent_settled({}, withEntries);
    events.agent_end({}, withEntries);
    const said = notices.filter((line) => line.startsWith("workroom: the model used ")).map((line) => JSON.parse(line.slice(25)));
    assert.deepEqual(said.map((t) => [t.input, t.output, t.cacheRead, t.cacheWrite]), [[26, 36, 675, 0], [5, 6, 0, 0], [7, 8, 0, 0], [3, 4, 0, 0], [1, 2, 0, 0]]);
  });
  await check("nothing is said where the adapter would show it as words", async () => {
    const heard = [];
    const { default: again } = await import(`${pathToFileURL(join(dir, "workroom-tools.mjs")).href}?old`);
    writeFileSync(join(dir, "servers.json"), "[]");
    await again({ registerTool: () => {}, on: (name) => heard.push(name) });
    assert.ok(!["message_start", "message_end", "session_compact", "agent_end", "agent_settled"].some((name) => heard.includes(name)), heard.join());
  });
} finally {
  events.session_shutdown?.();
  rmSync(dir, { recursive: true, force: true });
}
console.log(`pi-tools: ${checks} checks held`);
