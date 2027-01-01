// seconds: 25
// fits: crates/workroom/web-app/src/task/Asks.tsx crates/workroom/web-app/src/lib/words.ts crates/workroom/web-app/src/views/Overview.tsx
// A request to write or change a file reads in plain words whichever known agent asks: Model only's write_file and
// edit_file, and Antigravity CLI's edit_file, show the file's path from the project's folder and the text or marked old
// and new lines on the task page, Overview and Needs you. Unknown shapes and added tools stay JSON, unknown fields
// beside a known path stand by name, commands stay commands, and paths outside the session's work copy stay whole.
//   node pages-ask-file.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// Stand-in OpenAI chat server speaking streamed tool_calls like flow_model_chat.py's ChatServer.
const chat = http.createServer((req, res) => {
  let raw = "";
  req.on("data", (d) => (raw += d));
  req.on("end", () => {
    if (req.url === "/v1/models") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end('{"data":[{"id":"stand-in-chat"}]}');
      return;
    }
    const body = JSON.parse(raw || "{}");
    const newest = body.messages?.at(-1) ?? {};
    const last = String(newest.content ?? "").split("\n").at(-1) ?? "";
    let events = [];
    if (newest.role === "user" && last.startsWith("tools: ") && body.tools) {
      for (const [i, [name, args]] of JSON.parse(last.slice("tools: ".length)).entries()) {
        const text = JSON.stringify(args), mid = Math.floor(text.length / 2);
        events.push(
          { choices: [{ delta: { tool_calls: [{ index: i, id: `call_${i}`, type: "function", function: { name, arguments: "" } }] } }] },
          { choices: [{ delta: { tool_calls: [{ index: i, function: { arguments: text.slice(0, mid) } }] } }] },
          { choices: [{ delta: { tool_calls: [{ index: i, function: { arguments: text.slice(mid) } }] } }] },
        );
      }
      events.push({ choices: [{ delta: {}, finish_reason: "tool_calls" }] });
    } else {
      events = [
        { choices: [{ delta: { role: "assistant", content: "done" }, finish_reason: null }] },
        { choices: [{ delta: {}, finish_reason: "stop" }] },
      ];
    }
    res.writeHead(200, { "content-type": "text/event-stream" });
    for (const e of events) res.write(`data: ${JSON.stringify(e)}\n\n`);
    res.end("data: [DONE]\n\n");
  });
});
await new Promise((r) => chat.listen(0, "127.0.0.1", r));
const chatUrl = `http://127.0.0.1:${chat.address().port}`;

const w = await startWorkroom("pages-ask-file");
const { b, ok, get, post } = w;
const preOf = (sel) => b.evaluate(`document.querySelector(${JSON.stringify(sel)})?.textContent ?? ""`);

try {
  const folder = `${w.base}/shop`;
  fs.mkdirSync(folder);
  fs.writeFileSync(`${folder}/shopping-list.md`, "# Shopping list\n\n- Flour, 1 kg\n- Eggs, 12\n");
  const project_id = (await post("/api/projects", { path: folder, name: "Shop", keep_history: true })).id;
  await post("/api/accounts", { id: "mo", kind: "model", label: "Local model", base_url: chatUrl, model: "stand-in-chat", context_tokens: 8192 });
  await post("/api/accounts", { id: "ag", kind: "acp", label: "Antigravity stand-in", program: path.join(import.meta.dirname, "fake_acp.py") });
  await post("/api/settings", { key: "agent.kinds", value: "claude,mo,ag" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  const asks = async (title, prompt, kind) => {
    const { id } = await post("/api/tasks", { project_id, title, prompt, mode: "ask", ...(kind ? { kind } : {}) });
    await post(`/api/tasks/${id}/start`);
    await waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.length, `task ${id} to ask`, 30000);
    return id;
  };

  const moWrite = await asks("Model write", "tools: " + JSON.stringify([["write_file", {
    path: "shopping-list.md",
    content: "# Shopping list for the week\n\n- Flour, 1 kg\n- Eggs, 12\n",
  }]]), "mo");
  const moEdit = await asks("Model edit", "tools: " + JSON.stringify([["edit_file", {
    path: "shopping-list.md",
    old_text: "- Flour, 1 kg\n- Eggs, 12",
    new_text: "- Flour, 2 kg\n- Eggs, 12",
  }]]), "mo");
  const agyEdit = await asks("Antigravity edit", "agyedit shopping-list.md - Flour, 1 kg", "ag");
  const agyMany = await asks("Antigravity edits", `askuse acp:edit ${JSON.stringify({ Path: "shopping-list.md", Edits: [{ Target: "Flour", Replacement: "Oats" }, { Target: "Eggs", Replacement: "Duck eggs" }] })}`, "claude");
  const unknown = await asks("Unknown shape", `askuse acp:edit ${JSON.stringify({ target: "shopping-list.md", body: "one\ntwo" })}`, "claude");
  const otherKeys = await asks("Unknown edit keys", `askuse acp:edit ${JSON.stringify({ path: "shopping-list.md", old_str: "Flour", new_str: "Oats" })}`, "claude");
  const lookalike = `${w.base}/data/sessions/s1/work2/secret.txt`;
  const outside = "/srv/outside/secret.txt";
  const samePrefix = await asks("Look-alike path", `askuse Write ${JSON.stringify({ file_path: lookalike, content: "keep whole" })}`, "claude");
  const farPath = await asks("Outside path", `askuse Write ${JSON.stringify({ file_path: outside, content: "keep whole" })}`, "claude");
  const added = await asks("Added tool", `askuse mcp__other__save ${JSON.stringify({ path: "shopping-list.md", content: "one\ntwo" })}`, "claude");
  const cmd = await asks("Command", "bash touch hi.txt", "claude");

  const wantWrite = "shopping-list.md\n\n# Shopping list for the week\n\n- Flour, 1 kg\n- Eggs, 12\n";
  const wantEdit = "shopping-list.md\n\n- - Flour, 1 kg\n- - Eggs, 12\n+ - Flour, 2 kg\n+ - Eggs, 12";
  const wantAgy = "shopping-list.md\n\n- - Flour, 1 kg\n+ - Flour, 1 kg (changed)";
  const wantMany = "shopping-list.md\n\n- Flour\n+ Oats\n\n- Eggs\n+ Duck eggs";

  await w.open("overview");
  for (const [id, want, what] of [[moWrite, wantWrite, "Model only write_file"], [moEdit, wantEdit, "Model only edit_file"], [agyEdit, wantAgy, "Antigravity CLI edit_file"], [agyMany, wantMany, "Antigravity CLI Edits"]]) {
    await b.goto(`${w.url}#task-${id}`); await b.wait("#asks pre", 20000);
    const got = await preOf("#asks pre");
    ok(got === want && !got.includes("/sessions/s") && !got.includes("\\n"), `task page shows ${what} in plain words`, got);
  }
  await b.goto(`${w.url}#task-${unknown}`); await b.wait("#asks pre", 20000);
  const gotUnknown = await preOf("#asks pre");
  ok(gotUnknown.startsWith("{") && gotUnknown.includes('"target": "shopping-list.md"') && gotUnknown.includes('"body": "one\\ntwo"'), "an unknown shape is shown whole as JSON", gotUnknown);

  await b.goto(`${w.url}#task-${otherKeys}`); await b.wait("#asks pre", 20000);
  const gotOther = await preOf("#asks pre");
  ok(gotOther === "shopping-list.md\n\nnew_str: Oats\nold_str: Flour", "unknown edit keys beside a known path stand by name, never guessed as diff lines", gotOther);

  for (const [id, full, what] of [[samePrefix, lookalike, "a path starting with the same letters as work/"], [farPath, outside, "a path outside the project copy"]]) {
    await b.goto(`${w.url}#task-${id}`); await b.wait("#asks pre", 20000);
    ok((await preOf("#asks pre")) === `${full}\n\nkeep whole`, `${what} is left whole`, await preOf("#asks pre"));
  }

  await b.goto(`${w.url}#task-${added}`); await b.wait("#asks pre", 20000);
  const gotAdded = await preOf("#asks pre");
  ok(gotAdded.startsWith("{") && gotAdded.includes('"path": "shopping-list.md"') && gotAdded.includes('"content": "one\\ntwo"'), "an added tool without a service stays JSON", gotAdded);

  await b.goto(`${w.url}#task-${cmd}`); await b.wait("#asks pre", 20000);
  ok((await preOf("#asks pre")) === "$ touch hi.txt", "a command keeps its own form", await preOf("#asks pre"));

  // What Antigravity CLI writes, and a notebook's cell, whole: what has no place of its own stands by its name.
  const list = "# Shopping list\n- Flour", cell = { notebook_path: "sums.ipynb", cell_id: "c7" };
  for (const [tool, input, want, what] of [
    ["acp:edit", { Path: "new.md", Content: list, Overwrite: false }, `new.md\n\n${list}\n\nOverwrite: false`, "a file Antigravity CLI writes"],
    ["acp:edit", { Path: "new.md", Content: list, ArtifactMetadata: { a: 1 } }, `new.md\n\n${list}\n\nArtifactMetadata: {"a":1}`, "one with more about it"],
    ["acp:edit", { Path: "new.md", Target: "Flour", Replacement: "", Append: true }, "new.md\n\n- Flour\n+ \n\nAppend: true", "text it takes out"],
    ["acp:edit", { Content: list, Overwrite: true }, JSON.stringify({ Content: list, Overwrite: true }, null, 2), "a file with no path"],
    ["acp:delete", { Path: "new.md", Content: "x" }, "new.md\n\nContent: x", "a request that writes no file"],
    ["NotebookEdit", { ...cell, cell_type: "code", edit_mode: "insert", new_source: "a = 1\nb = 2" }, "sums.ipynb\n\na = 1\nb = 2\n\ncell_id: c7\ncell_type: code\nedit_mode: insert", "a new cell"],
    ["NotebookEdit", { notebook_path: "sums.ipynb", new_source: "a = 2" }, "sums.ipynb\n\na = 2", "a cell with nothing else said"],
    ["NotebookEdit", { ...cell, edit_mode: "delete", new_source: "" }, "sums.ipynb\n\ncell_id: c7\nedit_mode: delete\nnew_source: ", "a cell that is taken out"],
    ["mcp__other__run", { CommandLine: "ls", toolSummary: "Look" }, JSON.stringify({ CommandLine: "ls", toolSummary: "Look" }, null, 2), "an added tool with a CommandLine"],
    ["acp:execute", { Line: "ls" }, JSON.stringify({ Line: "ls" }, null, 2), "a command of an unknown shape"],
  ]) {
    const id = await asks(what, `askuse ${tool} ${JSON.stringify(input)}`, "claude");
    await b.goto(`${w.url}#task-${id}`); await b.wait("#asks pre", 20000);
    ok((await preOf("#asks pre")) === want && !/The agent says/.test(await b.text("#asks")), `the card shows ${what} as it is`, await preOf("#asks pre"));
  }

  // Overview and Needs you show the same words and the file icon (not a wrench).
  for (const [hash, box] of [["#overview", ""], ["#needs", "#needs-cards "]]) {
    await b.goto(`${w.url}${hash}`);
    for (const [id, want, what] of [[moWrite, wantWrite, "Model only write_file"], [moEdit, wantEdit, "Model only edit_file"], [agyEdit, wantAgy, "Antigravity CLI edit_file"], [agyMany, wantMany, "Antigravity CLI Edits"]]) {
      const sel = `${box}.need[data-task="${id}"]`;
      await b.wait(`${sel} pre`, 20000);
      ok((await preOf(`${sel} pre`)) === want, `${hash} shows ${what} in the same words`, await preOf(`${sel} pre`));
      const hasPen = await b.evaluate(`!!document.querySelector('${sel} svg.lucide-file-pen')`);
      const hasWrench = await b.evaluate(`!!document.querySelector('${sel} svg.lucide-wrench')`);
      ok(hasPen && !hasWrench, `${hash} shows a file icon for ${what}`, JSON.stringify({ hasPen, hasWrench }));
    }
  }
} catch (e) { await w.done(e); } finally { chat.close(); }
await w.done();
