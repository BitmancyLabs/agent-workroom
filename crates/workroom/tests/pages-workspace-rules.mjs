// seconds: 12
// fits: crates/workroom/web-app/src/views/Levels.tsx crates/workroom/web-app/src/lib/levels.ts crates/workroom/web-app/src/task/WhyThis.tsx crates/workroom/src/engine/levels.rs
// A person whose workspace.md holds its projects to asking reads in a project's settings, and on a task, which workspace it
// is, and why one that cannot be used holds back all it could.
//   node pages-workspace-rules.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-rules");
const { b, ok, get, post, fits } = w;
const COMMANDS = "#ps-levels-list [data-level-key='rules.commands']";
const file = `${w.base}/workspaces/research/workspace.md`;
const write = (limit) => fs.writeFileSync(file, `---\nschema_version: 1\nname: Research\n${limit}: ask\n---\nName your sources.\n`);
const settings = async () => {
  await w.open("tasks"); await b.reload(); await b.wait(`#project-table tr[data-project="${w.project.id}"] .project-settings-open`, 10000);
  await b.click(`#project-table tr[data-project="${w.project.id}"] .project-settings-open`); await b.wait(COMMANDS, 10000);
};
const levels = () => b.evaluate(`[...document.querySelectorAll("${COMMANDS} [data-level]")].map((e) => e.dataset.level).join()`);

try {
  await post(`/api/projects/${w.project.id}/settings`, { key: "rules.commands", value: "allow" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await post("/api/orgs/default/workspaces", { name: "Research" });
  await post(`/api/projects/${w.project.id}/settings`, { key: "workspace", value: "research" });

  write("rules.commands"); await settings();
  ok(/Held back by Research/.test(await b.text(COMMANDS)), "a value that the workspace holds back is said to be, by its name", await b.text(COMMANDS));
  await b.click(`${COMMANDS} [data-levels-toggle]`); await b.wait(`${COMMANDS} [data-level]`, 5000);
  ok(await levels() === "builtin,computer,org,workspace,project" && /The workspace Research holds this to/.test(await b.text(COMMANDS)), "opened, it is a level between the organization and the project", await b.text(COMMANDS));
  const rule = await b.evaluate(`(() => { const e = document.querySelector('#project-settings .setting[data-key="rules.commands"]'); return { locked: e.querySelector('button[data-value="allow"]').disabled, text: e.innerText }; })()`);
  ok(rule.locked && /The workspace Research holds this/.test(rule.text), "the rule's own row locks the looser word and says the same", JSON.stringify(rule));
  await b.viewport(390, 844); await b.settle();
  ok(await fits(), "it fits a phone"); await w.shot("workspace-levels-phone.png"); await b.viewport(1280, 900);

  const task = await post("/api/tasks", { project_id: w.project.id, title: "Why so", prompt: "say hi" });
  const why = async () => {
    await b.goto(`${w.url}#task-${task.id}`); await b.reload(); await b.wait("#d-why summary", 20000);
    await b.evaluate("document.querySelector('#d-why summary').click()"); await b.wait("#d-why [data-why='rules.commands']", 10000);
    return b.text("#d-why");
  };
  const said = await why();
  ok(/· Research/.test(said) && /told the notes of the workspace Research/.test(said), "a task's Details name the workspace that holds it, and whose notes its agent is told", said);

  write("rules.network"); const broken = await why();
  ok(/The workspace research cannot be used.*rules\.network/s.test(broken), "a workspace that cannot be used is said on the task, with the reason", broken);
  await settings();
  ok(/The workspace research cannot be used.*rules\.network/s.test(await b.text("#ps-levels-workspace")), "and in the project's settings", await b.text("#ps-levels"));
  await w.shot("workspace-cannot-be-used.png");

  await post(`/api/projects/${w.project.id}/settings`, { key: "workspace", value: "" });
  const lv = (await get(`/api/projects/${w.project.id}/settings`)).levels;
  ok(!lv.workspace && lv.order.length === 4, "in no workspace, the levels are as before", JSON.stringify(lv.order));
} catch (e) { await w.done(e); }
await w.done();
