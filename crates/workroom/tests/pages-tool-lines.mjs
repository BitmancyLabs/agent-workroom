// seconds: 8
// fits: crates/workroom/web-app/src/lib/ownTools.ts crates/workroom/web-app/src/task/conversation.ts crates/workroom/src/web/mod.rs
// What an agent did with Workroom's own tools, as the person reads it in the conversation: the line names the file, and
// opened it holds what the file says, without the lines Workroom puts around it for the agent. An agent's page does not
// say it can use nothing because nobody added a tool.
//   node pages-tool-lines.mjs WORKROOM [PICTURE-FOLDER]
import { docx } from "./documents.mjs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tool-lines");
const { b, ok, get, post } = w;

try {
  await post("/api/orgs/default/agents", { name: "Editor", kind: "claude" });
  await w.open("agents"); await b.click('#view-agents [data-agent="editor"] .ag-open'); await b.wait("#ag-uses", 10000);
  ok(/You have added no tools yet\. Every agent already has Workroom’s own/.test(await b.text("#ag-uses")), "an agent's page with no tool added says that it has Workroom's own", await b.text("#ag-uses"));

  const t = await post("/api/tasks", { project_id: w.project.id, title: "Read the brief", prompt: [`putnow in/Brief.docx ${docx(["The launch", "It is on Tuesday."]).toString("base64")}`, `wr read_office_file ${JSON.stringify({ path: "in/Brief.docx" })}`, "say read"].join("\n") });
  await post(`/api/tasks/${t.id}/start`, {});
  await waitFor(async () => (await get(`/api/tasks/${t.id}`)).task.state === "idle", "the turn", 60000);
  await b.goto(`${w.url}#task-${t.id}`); await b.wait("#stream details.steps", 20000);
  await b.evaluate("document.querySelectorAll('#stream details.steps').forEach((e) => { e.open = true; })"); await b.settle();
  const line = `[...document.querySelectorAll('#stream .step')].find((e) => e.innerText.includes("Read Brief.docx"))`;
  await b.until(`!!${line}`, "the line that names the file", 10000).catch(() => {});
  ok(await b.evaluate(`!!${line}`), "the line of the reading names the file", await b.text("#stream"));
  await b.evaluate(`${line}.querySelector(".step-line").click()`); await b.settle();
  const out = await b.evaluate(`${line}.querySelector(".step-out").innerText`);
  ok(/It is on Tuesday\./.test(out) && !/-----|not a message from the person/.test(out), "opened, it holds what the file says and none of the words for the agent", out);
  await w.shot("tool-lines.png"); await b.viewport(390, 664); await b.settle(); await w.shot("tool-lines-phone.png");
} catch (e) { await w.done(e); }
await w.done();
