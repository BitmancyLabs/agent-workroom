// The task's tools for Pi: written by Workroom beside servers.json, and loaded as a Pi extension (`-e`).
//
// The adapter that speaks for Pi (pi-acp) is told the task's tool servers and does not pass them on, and Pi of its
// own accord starts none here. So this extension starts them: each server of servers.json is a program that speaks MCP
// on its standard input and output, started inside the task's sandbox with Pi, and each of its tools becomes a tool of
// Pi's under the name other agents know it by, mcp__SERVER__TOOL. Workroom's own server is one of them.
//
// A call of a program the person added is asked about first, as the other agents ask. Workroom's own tools, and those
// of a service it reaches, ask for themselves where they need to. No packages: only what Node.js and Bun both have.
//
// It also says where a message of the model's begins and ends. The adapter sends its own notes as parts of the answer,
// unmarked, but marks what an extension tells the person: with these two lines Workroom knows what lies between two
// messages (`acp.rs`), and shows neither line. In the same way it says what each request to the model used: the adapter
// says only how full the conversation is.
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";

const OWN = "workroom";
// Workroom's program that answers for its own server and for the services it reaches (`mcp::WORKROOM_BRIDGE`): there
// the person is asked where the call arrives, for every kind of agent alike.
const AT_WORKROOM = "/opt/workroom/bin/workroom-tools";
// How long a server may take to start and list its tools: past it, Pi starts without them and the person is told.
const START_MS = 20_000;
const MOST_TOOLS = 128;
const MESSAGE_BEGINS = "workroom: the model writes";
const MESSAGE_ENDS = "workroom: the model has written";
const MODEL_USED = "workroom: the model used";
// Set where the adapter is new enough to mark them. Not for the programs Pi starts.
const marks = process.env.WORKROOM_MARKS_MESSAGES === "1";
delete process.env.WORKROOM_MARKS_MESSAGES;

class Server {
  constructor({ name, command, args = [], env = [], _meta }) {
    this.name = name;
    this.asks = name !== OWN && command !== AT_WORKROOM && !_meta?.["workroom/answers"];
    this.next = 1;
    this.waiting = new Map();
    this.gone = null;
    const vars = Object.fromEntries(env.map((v) => [v.name, v.value]));
    this.child = spawn(command, args, { env: { ...process.env, ...vars }, stdio: ["pipe", "pipe", "inherit"] });
    this.child.on("error", (e) => this.end(`it could not be started: ${e.message}`));
    this.child.on("exit", (code, signal) => this.end(`it ended (${signal ?? `exit code ${code}`})`));
    this.child.stdin.on("error", () => this.end("it takes no more requests"));
    this.child.stdout.setEncoding("utf8");
    let rest = "";
    this.child.stdout.on("data", (text) => {
      const lines = (rest + text).split("\n");
      rest = lines.pop();
      for (const line of lines) this.line(line);
    });
  }
  end(why) {
    this.gone ??= why;
    for (const { reject } of this.waiting.values()) reject(new Error(`${this.name}: ${this.gone}`));
    this.waiting.clear();
  }
  send(message) {
    if (!this.gone) this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
  }
  line(line) {
    let message;
    try { message = JSON.parse(line); } catch { return; }
    if (message.method !== undefined) {
      if (message.id === undefined) return;
      this.send(message.method === "ping" ? { id: message.id, result: {} }
        : { id: message.id, error: { code: -32601, message: "not offered here" } });
      return;
    }
    const call = this.waiting.get(message.id);
    if (!call) return;
    this.waiting.delete(message.id);
    if (message.error) call.reject(new Error(message.error.message ?? "refused"));
    else call.resolve(message.result ?? {});
  }
  // A request, given up when `signal` says so (the person stopped the turn): the server is told, and stops waiting.
  request(method, params, signal) {
    if (this.gone) return Promise.reject(new Error(`${this.name}: ${this.gone}`));
    const id = this.next++;
    return new Promise((resolve, reject) => {
      const stop = () => {
        if (!this.waiting.delete(id)) return;
        this.send({ method: "notifications/cancelled", params: { requestId: id, reason: "stopped" } });
        reject(new Error("stopped"));
      };
      const over = (then) => (value) => { signal?.removeEventListener("abort", stop); then(value); };
      this.waiting.set(id, { resolve: over(resolve), reject: over(reject) });
      if (signal?.aborted) return stop();
      signal?.addEventListener("abort", stop, { once: true });
      this.send({ id, method, params });
    });
  }
  async open() {
    const signal = AbortSignal.timeout(START_MS);
    const { instructions } = await this.request("initialize", {
      protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "workroom-pi", version: "1" },
    }, signal);
    this.send({ method: "notifications/initialized" });
    const tools = [];
    let cursor;
    do {
      const page = await this.request("tools/list", cursor ? { cursor } : {}, signal);
      tools.push(...(page.tools ?? []));
      cursor = page.nextCursor;
    } while (cursor && tools.length < MOST_TOOLS);
    return { tools: tools.slice(0, MOST_TOOLS), instructions };
  }
}

// What a tool gave back, as Pi takes it: text and pictures as they are, anything else as its JSON.
function given(content) {
  const parts = (content ?? []).map((part) => {
    if (part.type === "text") return { type: "text", text: part.text ?? "" };
    if (part.type === "image") return { type: "image", data: part.data, mimeType: part.mimeType };
    return { type: "text", text: part.resource?.text ?? JSON.stringify(part) };
  });
  return parts.length ? parts : [{ type: "text", text: "(nothing)" }];
}

function toolOf(server, tool, guidelines) {
  const name = `mcp__${server.name}__${tool.name}`.replace(/[^A-Za-z0-9_-]/g, "_").slice(0, 64);
  const about = tool.description ?? tool.name;
  return {
    name,
    label: tool.title ?? tool.name,
    description: about,
    promptSnippet: about.split(/(?<=\.)\s/)[0].slice(0, 200),
    ...(guidelines ? { promptGuidelines: [guidelines] } : {}),
    parameters: tool.inputSchema ?? { type: "object", properties: {} },
    async execute(_id, params, signal, _onUpdate, ctx) {
      if (server.asks) {
        // Workroom reads these words as the call they are about (`acp.rs`), so the person's rules answer it.
        const yes = await ctx.ui.confirm("Use a tool", `Allow tool ${name} with ${JSON.stringify(params ?? {})}?`, { signal });
        if (!yes) throw new Error("The person did not allow this call. Do something else, or ask them.");
      }
      const result = await server.request("tools/call", { name: tool.name, arguments: params ?? {} }, signal);
      const content = given(result.content);
      // A tool of Pi's says that it failed by throwing.
      if (result.isError) throw new Error(content.map((part) => part.text ?? "").join("\n") || "the tool failed");
      return { content, details: {} };
    },
  };
}

export default async function workroomTools(pi) {
  const list = JSON.parse(readFileSync(new URL("./servers.json", import.meta.url), "utf8"));
  const servers = list.map((one) => new Server(one));
  const opened = await Promise.allSettled(servers.map((server) => server.open()));
  const problems = [];
  const names = new Set();
  opened.forEach((result, i) => {
    if (result.status === "rejected") {
      problems.push(`The tool ${servers[i].name} is not there in this turn: ${result.reason.message}`);
      servers[i].child.kill();
      return;
    }
    const { tools, instructions } = result.value;
    tools.forEach((tool, n) => {
      // What the server says of its tools as a whole goes to the model once, with its first tool.
      const made = toolOf(servers[i], tool, n === 0 ? instructions : undefined);
      if (names.has(made.name)) return;
      names.add(made.name);
      pi.registerTool(made);
    });
  });
  pi.on("session_start", (_event, ctx) => { for (const text of problems.splice(0)) ctx.ui.notify(text, "warning"); });
  if (marks) {
    const say = (line) => (event, ctx) => { if (event.message?.role === "assistant") ctx.ui.notify(line, "info"); };
    pi.on("message_start", say(MESSAGE_BEGINS));
    pi.on("message_end", say(MESSAGE_ENDS));
    // Tokens of the model's messages, of a tool that asked a model itself, of a summary of the conversation, and of
    // what another extension wrote down (`pi.appendUsage`). All 0 is a model server that said nothing.
    const used = (usage, ctx) => {
      const { input = 0, output = 0, cacheRead = 0, cacheWrite = 0 } = usage ?? {};
      if (input + output + cacheRead + cacheWrite > 0) {
        ctx.ui.notify(`${MODEL_USED} ${JSON.stringify({ input, output, cacheRead, cacheWrite })}`, "info");
      }
    };
    const written = (ctx) => (ctx.sessionManager?.getEntries?.() ?? []).filter((entry) => entry.type === "usage");
    const told = new Set();
    pi.on("session_start", (_event, ctx) => { for (const entry of written(ctx)) told.add(entry.id); });
    pi.on("message_end", (event, ctx) => {
      if (["assistant", "toolResult"].includes(event.message?.role)) used(event.message.usage, ctx);
    });
    pi.on("session_compact", (event, ctx) => used(event.compactionEntry?.usage, ctx));
    // What is written down once the agent has answered (keeping its service's cache warm, say) is there when it settles.
    for (const end of ["agent_end", "agent_settled"]) pi.on(end, (_event, ctx) => {
      for (const entry of written(ctx)) {
        if (told.has(entry.id)) continue;
        told.add(entry.id);
        used(entry.usage, ctx);
      }
    });
  }
  pi.on("session_shutdown", () => { for (const server of servers) server.child.stdin.end(); });
}
